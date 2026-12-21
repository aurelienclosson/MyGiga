/// Bilingual UI language preference (`en` default, `fr` French).
enum Language {
  en('en', 'EN', 'English'),
  fr('fr', 'FR', 'Français');

  const Language(this.slug, this.code, this.nativeName);

  final String slug;
  final String code;
  final String nativeName;

  static Language fromSlug(String? raw) {
    return raw == 'fr' ? Language.fr : Language.en;
  }
}

/// Material Design 3 Espresso theme preference (`system`, `light`, `dark`).
enum ThemePreference {
  system('system'),
  light('light'),
  dark('dark');

  const ThemePreference(this.slug);

  final String slug;

  static ThemePreference fromSlug(String? raw) {
    switch (raw) {
      case 'light':
        return ThemePreference.light;
      case 'dark':
        return ThemePreference.dark;
      default:
        return ThemePreference.system;
    }
  }
}

/// Five NavigationRail destinations matching Rust `NavTab` slugs.
enum NavTab {
  accueil('accueil'),
  ventilation('ventilation'),
  overclocking('overclocking'),
  pilotes('pilotes'),
  systeme('systeme');

  const NavTab(this.slug);

  final String slug;

  static NavTab fromSlug(String? raw) {
    switch (raw) {
      case 'ventilation':
        return NavTab.ventilation;
      case 'overclocking':
        return NavTab.overclocking;
      case 'pilotes':
        return NavTab.pilotes;
      case 'systeme':
        return NavTab.systeme;
      default:
        return NavTab.accueil;
    }
  }
}

/// Synchronized ACPI/WMI fan + power performance profile.
enum PerfMode {
  silent('silent'),
  balanced('balanced'),
  performance('performance'),
  turboMax('turbo_max');

  const PerfMode(this.slug);

  final String slug;

  static PerfMode fromSlug(String? raw) {
    switch (raw) {
      case 'silent':
        return PerfMode.silent;
      case 'performance':
        return PerfMode.performance;
      case 'turbo_max':
        return PerfMode.turboMax;
      default:
        return PerfMode.balanced;
    }
  }
}

/// Intel Core `PERFBOOSTMODE` boost policy.
enum CpuBoostChoice {
  disabled('disabled'),
  efficientGaming('efficient_gaming'),
  aggressive('aggressive');

  const CpuBoostChoice(this.slug);

  final String slug;

  static CpuBoostChoice fromSlug(String? raw) {
    switch (raw) {
      case 'disabled':
        return CpuBoostChoice.disabled;
      case 'aggressive':
        return CpuBoostChoice.aggressive;
      default:
        return CpuBoostChoice.efficientGaming;
    }
  }
}

/// USB-HID `LampArray` RGB keyboard backlight effect.
enum KbEffectChoice {
  staticEffect('static'),
  breathing('breathing'),
  wave('wave'),
  cycling('cycling'),
  off('off');

  const KbEffectChoice(this.slug);

  final String slug;

  static KbEffectChoice fromSlug(String? raw) {
    switch (raw) {
      case 'breathing':
        return KbEffectChoice.breathing;
      case 'wave':
        return KbEffectChoice.wave;
      case 'cycling':
        return KbEffectChoice.cycling;
      case 'off':
        return KbEffectChoice.off;
      default:
        return KbEffectChoice.staticEffect;
    }
  }
}

/// EC battery charge limit choice (`60%`, `80%`, `100%`).
enum BatteryLimitChoice {
  desktop60('desktop60'),
  balanced80('balanced80'),
  travel100('travel100');

  const BatteryLimitChoice(this.slug);

  final String slug;

  static BatteryLimitChoice fromSlug(String? raw) {
    switch (raw) {
      case 'desktop60':
        return BatteryLimitChoice.desktop60;
      case 'travel100':
        return BatteryLimitChoice.travel100;
      default:
        return BatteryLimitChoice.balanced80;
    }
  }
}

/// Built-in 2D manual fan curve presets.
enum FanCurvePresetChoice {
  silent('silent'),
  linear('linear'),
  gaming('gaming'),
  max100('max100');

  const FanCurvePresetChoice(this.slug);

  final String slug;

  List<List<int>> get defaultPoints {
    switch (this) {
      case FanCurvePresetChoice.silent:
        return const [
          [35, 0],
          [50, 15],
          [65, 32],
          [75, 52],
          [85, 80],
          [92, 100],
        ];
      case FanCurvePresetChoice.linear:
        return const [
          [35, 20],
          [50, 35],
          [65, 55],
          [75, 70],
          [85, 85],
          [90, 100],
        ];
      case FanCurvePresetChoice.gaming:
        return const [
          [35, 25],
          [50, 42],
          [62, 60],
          [74, 78],
          [85, 90],
          [90, 100],
        ];
      case FanCurvePresetChoice.max100:
        return const [
          [35, 100],
          [50, 100],
          [65, 100],
          [75, 100],
          [85, 100],
          [95, 100],
        ];
    }
  }
}

/// Active fan curve channel when editing unlinked curves.
enum EditingFanTarget {
  cpuFan1('cpu_fan1'),
  gpuFan2('gpu_fan2');

  const EditingFanTarget(this.slug);

  final String slug;

  static EditingFanTarget fromSlug(String? raw) {
    return raw == 'gpu_fan2'
        ? EditingFanTarget.gpuFan2
        : EditingFanTarget.cpuFan1;
  }
}

/// 3-segment target selector on the Cooling view.
enum ManualCurveTarget {
  linked('linked'),
  cpuFan1('cpu_fan1'),
  gpuFan2('gpu_fan2');

  const ManualCurveTarget(this.slug);

  final String slug;
}

/// CDN distribution channel.
enum ReleaseChannel {
  release('release'),
  ptb('ptb'),
  canary('canary');

  const ReleaseChannel(this.slug);

  final String slug;

  static ReleaseChannel fromSlug(String? raw) {
    switch (raw) {
      case 'ptb':
        return ReleaseChannel.ptb;
      case 'canary':
        return ReleaseChannel.canary;
      default:
        return ReleaseChannel.release;
    }
  }
}

/// Update snooze duration options matching `PostponeMode` in Rust.
enum PostponeMode {
  hours1('1h'),
  hours4('4h'),
  hours8('8h'),
  hours24('24h'),
  never('never');

  const PostponeMode(this.slug);

  final String slug;

  bool get supportsAutoInstallOnDue => this != PostponeMode.never;

  static PostponeMode fromSlug(String? raw) {
    switch (raw) {
      case '4h':
        return PostponeMode.hours4;
      case '8h':
        return PostponeMode.hours8;
      case '24h':
        return PostponeMode.hours24;
      case 'never':
        return PostponeMode.never;
      default:
        return PostponeMode.hours1;
    }
  }
}
