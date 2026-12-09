#include "src/platform.h"

#include <QtCore/QDir>
#include <QtCore/QStringList>
#include <QtCore/QtGlobal>
#include <QtCore/QMetaObject>
#include <QtCore/QObject>
#include <QtCore/QString>
#include <QtGui/QAccessible>
#include <QtGui/QIcon>
#include <QtQuick/QQuickItem>
#include <QtQuick/QQuickWindow>
#include <QtQuickControls2/QQuickStyle>

void choose_style(const QQmlApplicationEngine& engine)
{
    const QString desktop = QStringLiteral("org.kde.desktop");
    const QString chosen = QQuickStyle::name();
    if (!chosen.isEmpty() && chosen != desktop) {
        return;
    }
    // why: the style is found by the engine's import paths, Qt's own directories and no file of the app's (ADR 0008); a style
    // that is missing makes the QML fail to load
    for (const QString& path : engine.importPathList()) {
        if (QDir(path).exists(QStringLiteral("org/kde/desktop/qmldir"))) {
            QQuickStyle::setStyle(desktop);
            return;
        }
    }
    QQuickStyle::setStyle(QStringLiteral("Basic"));
}

void choose_icon_theme()
{
    // why: outside Plasma the platform theme's icon theme (Adwaita, say) lacks the Breeze names the QML uses; Qt looks in the
    // fallback theme for what the current one misses, so Breeze, where installed, fills the gap without KF6IconThemes (ADR 0008)
    QIcon::setFallbackThemeName(QStringLiteral("breeze"));
}

bool trigger(const QQmlApplicationEngine& engine, const QString& name)
{
    for (QObject* root : engine.rootObjects()) {
        if (QObject* action = root->findChild<QObject*>(name)) {
            return action->property("enabled").toBool() && QMetaObject::invokeMethod(action, "trigger");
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

void set_activation_token(const QString& token)
{
    // why: Qt's Wayland integration takes the token of an activation from this variable (xdg-activation-v1)
    qputenv("XDG_ACTIVATION_TOKEN", token.toUtf8());
}

bool loaded(const QQmlApplicationEngine& engine)
{
    return !engine.rootObjects().isEmpty();
}
