#include "src/platform.h"

#include <QtCore/QDir>
#include <QtCore/QStringList>
#include <QtCore/QtGlobal>
#include <QtCore/QMetaObject>
#include <QtCore/QObject>
#include <QtCore/QString>
#include <QtCore/QCoreApplication>
#include <QtGui/QAccessible>
#include <QtGui/QKeyEvent>
#include <QtGui/QGuiApplication>
#include <QtGui/QIcon>
#include <QtQuick/QQuickItem>
#include <QtQuick/QQuickWindow>
#include <QtQuickControls2/QQuickStyle>

namespace {

enum class Style { Desktop, Union, Basic, Other };

// The policy is independent of the Qt import paths, so all its cases are checked at compile time.
constexpr Style available_style(Style chosen, bool desktop_installed, bool union_installed)
{
    if (chosen == Style::Other || (chosen == Style::Union && union_installed)) {
        return chosen;
    }
    return desktop_installed ? Style::Desktop : Style::Basic;
}

static_assert(available_style(Style::Desktop, true, true) == Style::Desktop);
static_assert(available_style(Style::Desktop, false, true) == Style::Basic);
static_assert(available_style(Style::Union, true, true) == Style::Union);
static_assert(available_style(Style::Union, false, true) == Style::Union);
static_assert(available_style(Style::Union, true, false) == Style::Desktop);
static_assert(available_style(Style::Union, false, false) == Style::Basic);
static_assert(available_style(Style::Other, false, false) == Style::Other);

bool style_installed(const QQmlApplicationEngine& engine, const QString& module)
{
    // why: the engine knows the actual import paths, including those inside a Flatpak; a missing module makes QML fail to load
    for (const QString& path : engine.importPathList()) {
        if (QDir(path).exists(module)) {
            return true;
        }
    }
    return false;
}

} // namespace

void choose_style(const QQmlApplicationEngine& engine)
{
    const QString desktop = QStringLiteral("org.kde.desktop");
    const QString union_style = QStringLiteral("org.kde.union");
    const QString chosen = QQuickStyle::name();
    if (!chosen.isEmpty() && chosen != desktop && chosen != union_style) {
        return;
    }
    const auto requested = chosen == union_style ? Style::Union : Style::Desktop;
    const auto available = available_style(
        requested, style_installed(engine, QStringLiteral("org/kde/desktop/qmldir")),
        style_installed(engine, QStringLiteral("org/kde/union/qmldir")));
    if (available == Style::Union) {
        return;
    }
    QQuickStyle::setStyle(available == Style::Desktop ? desktop : QStringLiteral("Basic"));
}

QString current_style()
{
    return QQuickStyle::name();
}

void choose_icon_theme()
{
    // why: outside Plasma the platform theme's icon theme (Adwaita, say) lacks the Breeze names the QML uses; Qt looks in the
    // fallback theme for what the current one misses, so Breeze, where installed, fills the gap without KF6IconThemes (ADR 0008)
    QIcon::setFallbackThemeName(QStringLiteral("breeze"));
}

namespace {

// The first visible item named `name` under `item`, in the item tree: a Repeater's delegates in an open dialog are items of
// the window's overlay, and no QObject child of the window's.
QQuickItem* find_item(QQuickItem* item, const QString& name)
{
    if (!item->isVisible()) {
        return nullptr;
    }
    if (item->objectName() == name) {
        return item;
    }
    for (QQuickItem* child : item->childItems()) {
        if (QQuickItem* found = find_item(child, name)) {
            return found;
        }
    }
    return nullptr;
}

} // namespace

bool trigger(const QQmlApplicationEngine& engine, const QString& name)
{
    for (QObject* root : engine.rootObjects()) {
        // a page made again (the drawer's) leaves its old copy, whose dialogs stay closed, and a panel opened again may leave one
        // not deleted yet: the user's is enabled, and an item of theirs is on screen
        QList<QObject*> found = root->findChildren<QObject*>(name);
        if (auto* window = qobject_cast<QQuickWindow*>(root)) {
            if (QQuickItem* item = find_item(window->contentItem(), name)) {
                found.append(item);
            }
        }
        for (QObject* object : found) {
            const auto* item = qobject_cast<QQuickItem*>(object);
            if (object->property("enabled").toBool() && (item == nullptr || item->isVisible())) {
                // an action triggers; a button that is not an action's (a radio button of a Repeater) is clicked
                const char* press = object->metaObject()->indexOfMethod("trigger()") >= 0 ? "trigger" : "click";
                return QMetaObject::invokeMethod(object, press);
            }
        }
    }
    return false;
}

bool choose(const QQmlApplicationEngine& engine, const QString& name, const QString& key)
{
    for (QObject* root : engine.rootObjects()) {
        auto* window = qobject_cast<QQuickWindow*>(root);
        QQuickItem* list = window != nullptr ? find_item(window->contentItem(), name) : nullptr;
        if (list == nullptr || !list->isEnabled()) {
            continue;
        }
        const auto row = static_cast<int>(list->property("keys").toStringList().indexOf(key));
        return row >= 0 && list->setProperty("currentIndex", row)
            && QMetaObject::invokeMethod(list, "activated", Q_ARG(int, row));
    }
    return false;
}

bool enter(const QQmlApplicationEngine& engine, const QString& name, const QString& text)
{
    for (QObject* root : engine.rootObjects()) {
        auto* window = qobject_cast<QQuickWindow*>(root);
        QQuickItem* field = window != nullptr ? find_item(window->contentItem(), name) : nullptr;
        if (field != nullptr && field->isEnabled()) {
            return field->setProperty("text", text);
        }
    }
    return false;
}

namespace {

// The roles a user acts on: each needs a name a screen reader says.
bool is_control(QAccessible::Role role)
{
    switch (role) {
    case QAccessible::Button:
    case QAccessible::CheckBox:
    case QAccessible::RadioButton:
    case QAccessible::ComboBox:
    case QAccessible::EditableText:
    case QAccessible::ListItem:
    case QAccessible::PageTab:
    case QAccessible::MenuItem:
    case QAccessible::Slider:
    case QAccessible::SpinBox:
    case QAccessible::Link:
        return true;
    default:
        return false;
    }
}

// Kirigami's GlobalDrawer draws a separator action as an action item with no text: a line, not a control.
bool is_drawer_separator(const QQuickItem* item)
{
    const auto* action = item->property("tAction").value<QObject*>();
    return action != nullptr && action->property("separator").toBool();
}

void collect_unnamed(QQuickItem* item, QStringList& found)
{
    if (!item->isVisible() || is_drawer_separator(item)) {
        return;
    }
    if (QAccessibleInterface* face = QAccessible::queryAccessibleInterface(item)) {
        // the pairs are the other object and what it is to this one: here, its label (Kirigami.FormLayout's buddy)
        const bool labelled = !face->relations(QAccessible::Label).isEmpty();
        // a read-only text says what it holds, as a label does
        const bool reads = face->state().readOnly && face->textInterface() != nullptr
            && !face->textInterface()->text(0, face->textInterface()->characterCount()).trimmed().isEmpty();
        if (is_control(face->role()) && face->text(QAccessible::Name).trimmed().isEmpty() && !labelled && !reads) {
            QStringList path;
            for (QQuickItem* up = item; up != nullptr; up = up->parentItem()) {
                path.prepend(QString::fromUtf8(up->metaObject()->className()));
            }
            found.append(QStringLiteral("%1 \"%2\" (role %3): %4")
                             .arg(QString::fromUtf8(item->metaObject()->className()), item->objectName())
                             .arg(static_cast<int>(face->role()))
                             .arg(path.join(QLatin1Char('/'))));
        }
        // a control's parts (a combo box's text, a button's label) are the control's, which a screen reader names
        if (is_control(face->role())) {
            return;
        }
    }
    for (QQuickItem* child : item->childItems()) {
        collect_unnamed(child, found);
    }
}

} // namespace

QString unnamed_controls(const QQmlApplicationEngine& engine)
{
    // why: the controls name themselves from their text only while accessibility is active, which the offscreen platform
    // never makes it; this tells them it is, as a screen reader's arrival does
    QAccessible::setActive(true);
    QStringList found;
    for (QObject* root : engine.rootObjects()) {
        if (auto* window = qobject_cast<QQuickWindow*>(root)) {
            collect_unnamed(window->contentItem(), found);
        }
    }
    return found.join(QLatin1Char('\n'));
}

void keep_running_without_window()
{
    // why: a window that hides to the tray must not end the app, which Qt does by default when the last window closes
    QGuiApplication::setQuitOnLastWindowClosed(false);
}

void set_activation_token(const QString& token)
{
    // why: Qt's Wayland integration takes the token of an activation from this variable (xdg-activation-v1)
    qputenv("XDG_ACTIVATION_TOKEN", token.toUtf8());
}

namespace {

QQuickWindow* window_of(const QQmlApplicationEngine& engine)
{
    for (QObject* root : engine.rootObjects()) {
        if (auto* window = qobject_cast<QQuickWindow*>(root)) {
            return window;
        }
    }
    return nullptr;
}

} // namespace

bool press_key(const QQmlApplicationEngine& engine, int key)
{
    QQuickWindow* window = window_of(engine);
    if (window == nullptr) {
        return false;
    }
    window->requestActivate();
    const auto code = static_cast<Qt::Key>(key);
    QKeyEvent press(QEvent::KeyPress, code, Qt::NoModifier);
    QKeyEvent release(QEvent::KeyRelease, code, Qt::NoModifier);
    QCoreApplication::sendEvent(window, &press);
    QCoreApplication::sendEvent(window, &release);
    return true;
}

QString focused(const QQmlApplicationEngine& engine)
{
    QQuickWindow* window = window_of(engine);
    for (QQuickItem* item = window != nullptr ? window->activeFocusItem() : nullptr; item != nullptr; item = item->parentItem()) {
        if (!item->objectName().isEmpty()) {
            return item->objectName();
        }
    }
    return {};
}

bool shown(const QQmlApplicationEngine& engine, const QString& name)
{
    for (QObject* root : engine.rootObjects()) {
        for (QObject* object : root->findChildren<QObject*>(name)) {
            if (object->property("visible").toBool()) {
                return true;
            }
        }
    }
    return false;
}

bool loaded(const QQmlApplicationEngine& engine)
{
    return !engine.rootObjects().isEmpty();
}

bool grab(const QQmlApplicationEngine& engine, const QString& path)
{
    QQuickWindow* window = window_of(engine);
    return window != nullptr && window->grabWindow().save(path, "PNG");
}
