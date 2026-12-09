#include "src/platform.h"

#include <QtCore/QDir>
#include <QtCore/QString>
#include <QtCore/QtGlobal>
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

void set_activation_token(const QString& token)
{
    // why: Qt's Wayland integration takes the token of an activation from this variable (xdg-activation-v1)
    qputenv("XDG_ACTIVATION_TOKEN", token.toUtf8());
}
