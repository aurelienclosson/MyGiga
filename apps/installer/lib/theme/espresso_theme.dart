/// Material Design 3 Espresso Light & Dark theme definitions for the MyGiga Installer.
library;

// ignore: deprecated_member_use
import 'package:flutter/material.dart';

/// Official Material Design 3 Espresso color schemes.
class EspressoTheme {
  const EspressoTheme._();

  /// Dark Espresso `ColorScheme` (`Brightness.dark`).
  static const ColorScheme darkColorScheme = ColorScheme(
    brightness: Brightness.dark,
    surface: Color(0xFF15110F),
    surfaceContainerLowest: Color(0xFF100C0A),
    surfaceContainerLow: Color(0xFF1D1714),
    surfaceContainer: Color(0xFF241D19),
    surfaceContainerHigh: Color(0xFF2F2621),
    surfaceContainerHighest: Color(0xFF3A2F29),
    primary: Color(0xFFE5BFA0),
    onPrimary: Color(0xFF422B16),
    primaryContainer: Color(0xFF5B412A),
    onPrimaryContainer: Color(0xFFFFDCBE),
    secondary: Color(0xFFD7C2B4),
    onSecondary: Color(0xFF3A2D24),
    secondaryContainer: Color(0xFF4D4139),
    onSecondaryContainer: Color(0xFFF5DFD1),
    tertiary: Color(0xFFCBC795),
    onTertiary: Color(0xFF32310B),
    tertiaryContainer: Color(0xFF494720),
    onTertiaryContainer: Color(0xFFE8E3AF),
    error: Color(0xFFFFB4AB),
    onError: Color(0xFF690005),
    errorContainer: Color(0xFF93000A),
    onErrorContainer: Color(0xFFFFDAD6),
    onSurface: Color(0xFFEDE0DA),
    onSurfaceVariant: Color(0xFFD4C3B8),
    outline: Color(0xFF9D8E84),
    outlineVariant: Color(0xFF51443C),
    inverseSurface: Color(0xFFEDE0DA),
    onInverseSurface: Color(0xFF362F2B),
    inversePrimary: Color(0xFF72543C),
  );

  /// Light Espresso `ColorScheme` (`Brightness.light`).
  static const ColorScheme lightColorScheme = ColorScheme(
    brightness: Brightness.light,
    surface: Color(0xFFFBF5F1),
    surfaceContainerLowest: Color(0xFFFFFFFF),
    surfaceContainerLow: Color(0xFFF5ECE6),
    surfaceContainer: Color(0xFFEFE5DE),
    surfaceContainerHigh: Color(0xFFE7DCD4),
    surfaceContainerHighest: Color(0xFFDFD2C8),
    primary: Color(0xFF72543C),
    onPrimary: Color(0xFFFFFFFF),
    primaryContainer: Color(0xFFFDDCC0),
    onPrimaryContainer: Color(0xFF291605),
    secondary: Color(0xFF6A5B50),
    onSecondary: Color(0xFFFFFFFF),
    secondaryContainer: Color(0xFFEBDDD3),
    onSecondaryContainer: Color(0xFF251911),
    tertiary: Color(0xFF616036),
    onTertiary: Color(0xFFFFFFFF),
    tertiaryContainer: Color(0xFFE7E4B0),
    onTertiaryContainer: Color(0xFF1D1C00),
    error: Color(0xFFBA1A1A),
    onError: Color(0xFFFFFFFF),
    errorContainer: Color(0xFFFFDAD6),
    onErrorContainer: Color(0xFF410002),
    onSurface: Color(0xFF201A17),
    onSurfaceVariant: Color(0xFF51443C),
    outline: Color(0xFF84746A),
    outlineVariant: Color(0xFFD7C2B8),
    inverseSurface: Color(0xFF362F2B),
    onInverseSurface: Color(0xFFFAEEE8),
    inversePrimary: Color(0xFFE5BFA0),
  );

  /// Builds the Material Design 3 `ThemeData` for the given Espresso [ColorScheme].
  static ThemeData buildTheme(ColorScheme scheme) {
    return ThemeData(
      useMaterial3: true,
      colorScheme: scheme,
      fontFamily: 'Roboto',
      scaffoldBackgroundColor: scheme.surface,
      cardTheme: CardThemeData(
        elevation: 0,
        margin: EdgeInsets.zero,
        color: scheme.surfaceContainerLow,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(12),
        ),
      ),
      dividerTheme: DividerThemeData(
        color: scheme.outlineVariant,
        thickness: 1,
        space: 1,
      ),
      snackBarTheme: SnackBarThemeData(
        behavior: SnackBarBehavior.floating,
        insetPadding: const EdgeInsets.fromLTRB(16, 0, 16, 64),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(10),
        ),
      ),
      inputDecorationTheme: InputDecorationTheme(
        isDense: true,
        filled: true,
        fillColor: scheme.surface,
        contentPadding: const EdgeInsets.symmetric(
          horizontal: 12,
          vertical: 10,
        ),
        border: OutlineInputBorder(
          borderRadius: BorderRadius.circular(10),
          borderSide: BorderSide(color: scheme.outlineVariant),
        ),
        enabledBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(10),
          borderSide: BorderSide(color: scheme.outlineVariant),
        ),
        focusedBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(10),
          borderSide: BorderSide(color: scheme.primary, width: 1.5),
        ),
      ),
      segmentedButtonTheme: SegmentedButtonThemeData(
        style: SegmentedButton.styleFrom(
          visualDensity: VisualDensity.compact,
          tapTargetSize: MaterialTapTargetSize.shrinkWrap,
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
        ),
      ),
    );
  }
}
