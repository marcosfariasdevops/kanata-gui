#include "src/platform.h"

#include <QtCore/QDir>
#include <QtCore/QtGlobal>
#include <QtCore/QMetaObject>
#include <QtCore/QObject>
#include <QtCore/QString>
#include <QtGui/QIcon>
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

void set_activation_token(const QString& token)
{
    // why: Qt's Wayland integration takes the token of an activation from this variable (xdg-activation-v1)
    qputenv("XDG_ACTIVATION_TOKEN", token.toUtf8());
}

bool loaded(const QQmlApplicationEngine& engine)
{
    return !engine.rootObjects().isEmpty();
}
