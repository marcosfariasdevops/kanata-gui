#pragma once

#include <QtQml/QQmlApplicationEngine>

// Picks the org.kde.desktop QtQuick Controls style where no style is chosen and it is installed, as Plasma's platform theme
// does, so the app looks the same outside Plasma; falls back to Qt's Basic style when it is asked for and missing.
void choose_style(const QQmlApplicationEngine& engine);
