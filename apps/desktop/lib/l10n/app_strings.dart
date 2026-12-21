import '../models/desktop_enums.dart';

/// Zero-dependency bilingual English (default) / French localization helpers.
class AppStrings {
  const AppStrings._();

  static String tr(Language lang, String en, String fr) {
    return lang == Language.fr ? fr : en;
  }

  static String navLabel(Language lang, NavTab tab) {
    switch (tab) {
      case NavTab.accueil:
        return tr(lang, 'Home', 'Accueil');
      case NavTab.ventilation:
        return tr(lang, 'Cooling', 'Ventilation');
      case NavTab.overclocking:
        return tr(lang, 'Overclock', 'Overclock');
      case NavTab.pilotes:
        return tr(lang, 'Drivers', 'Pilotes');
      case NavTab.systeme:
        return tr(lang, 'System', 'Système');
    }
  }

  static String pageTitle(Language lang, NavTab tab) {
    switch (tab) {
      case NavTab.accueil:
        return tr(lang, 'Dashboard', 'Tableau de bord');
      case NavTab.ventilation:
        return tr(lang, 'Manual Fan Curve', 'Courbe de ventilation manuelle');
      case NavTab.overclocking:
        return tr(lang, 'GPU & CPU Overclocking Studio',
            'Studio Overclocking GPU & CPU');
      case NavTab.pilotes:
        return tr(
            lang, 'Drivers & System Updates', 'Pilotes & Mises à jour système');
      case NavTab.systeme:
        return tr(lang, 'System & RGB Keyboard', 'Système & Clavier RGB');
    }
  }

  static String perfModeLabel(Language lang, PerfMode mode) {
    switch (mode) {
      case PerfMode.silent:
        return tr(lang, 'Silent', 'Silencieux');
      case PerfMode.balanced:
        return tr(lang, 'Balanced', 'Équilibré');
      case PerfMode.performance:
        return tr(lang, 'Performance', 'Performance');
      case PerfMode.turboMax:
        return tr(lang, 'Turbo', 'Turbo');
    }
  }

  static String perfModeDesc(Language lang, PerfMode mode) {
    switch (mode) {
      case PerfMode.silent:
        return tr(
          lang,
          '50 W Eco envelope • Quiet acoustics and maximum battery life',
          'Enveloppe Eco 50 W • Ventilation discrète et autonomie maximale',
        );
      case PerfMode.balanced:
        return tr(
          lang,
          'Smooth, cool, and quiet everyday operation',
          'Usage quotidien fluide, frais et silencieux',
        );
      case PerfMode.performance:
        return tr(
          lang,
          '85 W Dynamic Boost unlocked • Efficient CPU Boost (-10 °C in games)',
          'Dynamic Boost 85 W débloqué • CPU Boost efficace (-10 °C en jeu)',
        );
      case PerfMode.turboMax:
        return tr(
          lang,
          '100% fan cooling & maximum CPU/GPU sustained power',
          'Refroidissement 100 % & puissance CPU/GPU maximale',
        );
    }
  }

  static String cpuBoostLabel(Language lang, CpuBoostChoice boost) {
    switch (boost) {
      case CpuBoostChoice.disabled:
        return tr(lang, 'Disabled', 'Désactivé');
      case CpuBoostChoice.efficientGaming:
        return tr(lang, 'Efficient (-10 °C)', 'Efficace (-10 °C)');
      case CpuBoostChoice.aggressive:
        return tr(lang, 'Aggressive', 'Agressif');
    }
  }

  static String batteryLimitLabel(Language lang, BatteryLimitChoice limit) {
    switch (limit) {
      case BatteryLimitChoice.desktop60:
        return tr(lang, '60% Desktop', '60 % Bureau');
      case BatteryLimitChoice.balanced80:
        return tr(lang, '80% Balanced', '80 % Équilibré');
      case BatteryLimitChoice.travel100:
        return tr(lang, '100% Travel', '100 % Voyage');
    }
  }

  static String fanPresetLabel(Language lang, FanCurvePresetChoice preset) {
    switch (preset) {
      case FanCurvePresetChoice.silent:
        return tr(lang, 'Silent', 'Silencieux');
      case FanCurvePresetChoice.linear:
        return tr(lang, 'Linear', 'Linéaire');
      case FanCurvePresetChoice.gaming:
        return 'Gaming';
      case FanCurvePresetChoice.max100:
        return 'Max 100%';
    }
  }

  static String kbEffectLabel(Language lang, KbEffectChoice effect) {
    switch (effect) {
      case KbEffectChoice.staticEffect:
        return tr(lang, 'Static', 'Statique');
      case KbEffectChoice.breathing:
        return tr(lang, 'Breath.', 'Resp.');
      case KbEffectChoice.wave:
        return tr(lang, 'Wave', 'Vague');
      case KbEffectChoice.cycling:
        return 'Cycle';
      case KbEffectChoice.off:
        return tr(lang, 'Off', 'Éteint');
    }
  }

  static String themeLabel(Language lang, ThemePreference pref) {
    switch (pref) {
      case ThemePreference.light:
        return tr(lang, 'Light', 'Clair');
      case ThemePreference.dark:
        return tr(lang, 'Dark', 'Sombre');
      case ThemePreference.system:
        return tr(lang, 'System', 'Système');
    }
  }

  static String driverCategoryLabel(Language lang, String category) {
    switch (category) {
      case 'DiscreteGpu':
        return tr(lang, 'Discrete GPU', 'GPU Dédié (NVIDIA)');
      case 'IntegratedGpu':
        return tr(lang, 'Integrated GPU', 'iGPU Intégré (Intel)');
      case 'Wireless':
        return tr(lang, 'Wi-Fi', 'Wi-Fi Sans Fil');
      case 'Bluetooth':
        return 'Bluetooth';
      case 'Ethernet':
        return tr(lang, 'Ethernet', 'Réseau Ethernet');
      case 'Audio':
        return tr(lang, 'Audio', 'Audio & Son');
      case 'Storage':
        return tr(lang, 'NVMe Storage', 'Stockage NVMe');
      case 'Chipset':
        return tr(lang, 'Chipset', 'Chipset');
      case 'BiosFirmware':
        return tr(lang, 'BIOS / Firmware', 'BIOS / Firmware');
      default:
        return category;
    }
  }

  static String postponeLabel(Language lang, PostponeMode mode) {
    switch (mode) {
      case PostponeMode.hours1:
        return tr(lang, 'In 1 hour', 'Dans 1 heure');
      case PostponeMode.hours4:
        return tr(lang, 'In 4 hours', 'Dans 4 heures');
      case PostponeMode.hours8:
        return tr(lang, 'In 8 hours', 'Dans 8 heures');
      case PostponeMode.hours24:
        return tr(lang, 'Tomorrow (24 h)', 'Demain (24 h)');
      case PostponeMode.never:
        return tr(lang, 'Skip this version', 'Ignorer cette version');
    }
  }
}
