#include "src/platform.h"

#include <QtCore/QDir>
#include <QtCore/QString>
#include <QtQuickControls2/QQuickStyle>

// why: the style is found by import path, which the engine knows and Qt does not; a style that is missing makes the QML fail
// to load
void choose_style(const QQmlApplicationEngine& engine)
{
    const QString desktop = QStringLiteral("org.kde.desktop");
    const QString chosen = QQuickStyle::name();
    if (!chosen.isEmpty() && chosen != desktop) {
        return;
    }
    for (const QString& path : engine.importPathList()) {
        if (QDir(path).exists(QStringLiteral("org/kde/desktop/qmldir"))) {
            QQuickStyle::setStyle(desktop);
            return;
        }
    }
    QQuickStyle::setStyle(QStringLiteral("Basic"));
}
