#pragma once

#include <QtQml/QQmlApplicationEngine>

// Picks the org.kde.desktop QtQuick Controls style where no style is chosen and it is installed, as Plasma's platform theme
// does, so the app looks the same outside Plasma; falls back to Qt's Basic style when it is asked for and missing.
void choose_style(const QQmlApplicationEngine& engine);

// Hands the activation token of a second launch to Qt, which a Wayland compositor asks for before it lets a window take the
// focus; call it just before the window is raised.
void set_activation_token(const QString& token);
