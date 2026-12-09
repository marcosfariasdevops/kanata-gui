#include "src/platform.h"

#include <QtCore/QDir>
#include <QtCore/QMetaObject>
#include <QtCore/QObject>
#include <QtCore/QString>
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

bool trigger(const QQmlApplicationEngine& engine, const QString& name)
{
    for (QObject* root : engine.rootObjects()) {
        if (QObject* action = root->findChild<QObject*>(name)) {
            return action->property("enabled").toBool() && QMetaObject::invokeMethod(action, "trigger");
        }
    }
    return false;
}

bool loaded(const QQmlApplicationEngine& engine)
{
    return !engine.rootObjects().isEmpty();
}
