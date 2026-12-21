/// Bilingual localization catalog (`English` default / `French`) for the MyGiga Installer.
library;

/// Supported UI languages for the MyGiga Installer.
enum AppLanguage {
  en('en', 'EN'),
  fr('fr', 'FR');

  const AppLanguage(this.configCode, this.badgeLabel);

  /// Lowercase config code (`en` or `fr`) shared with Rust FFI.
  final String configCode;

  /// Short uppercase toggle label (`EN` or `FR`).
  final String badgeLabel;

  /// Toggles between English and French.
  AppLanguage get toggled => this == en ? fr : en;

  /// Parses an FFI config string into [AppLanguage], defaulting to [AppLanguage.en].
  static AppLanguage fromConfig(String? raw) {
    switch (raw?.trim().toLowerCase()) {
      case 'fr':
        return AppLanguage.fr;
      case 'en':
      default:
        return AppLanguage.en;
    }
  }
}

/// Bilingual strings lookup for the installer and uninstaller UI.
class InstallerStrings {
  const InstallerStrings._(this.lang);

  /// Active language.
  final AppLanguage lang;

  /// Returns the localized string catalog for [lang].
  factory InstallerStrings.of(AppLanguage lang) => InstallerStrings._(lang);

  bool get _fr => lang == AppLanguage.fr;

  String windowTitle({required bool isUninstall}) {
    if (isUninstall) {
      return _fr ? 'Désinstallation de MyGiga' : 'MyGiga Uninstaller';
    }
    return _fr ? 'Installation de MyGiga' : 'MyGiga Setup';
  }

  String headerTitle({required bool isUninstall}) {
    if (isUninstall) {
      return _fr ? 'Désinstaller MyGiga' : 'Uninstall MyGiga';
    }
    return _fr ? 'Installer MyGiga' : 'Install MyGiga';
  }

  String get hardwareSubtitle => 'Gigabyte Gaming A16';

  String get lightThemeLabel => _fr ? 'Clair' : 'Light';
  String get darkThemeLabel => _fr ? 'Sombre' : 'Dark';
  String get systemThemeLabel => _fr ? 'Système' : 'System';

  String get cycleThemeTooltip =>
      _fr ? 'Changer le thème Espresso' : 'Cycle Espresso theme';
  String get switchLanguageTooltip =>
      _fr ? 'Switch to English' : 'Passer en français';

  String folderTitle({required bool isUninstall}) {
    if (isUninstall) {
      return _fr ? 'Dossier installé' : 'Installed folder';
    }
    return _fr ? 'Dossier d\'installation' : 'Destination folder';
  }

  String get folderPlaceholder =>
      _fr ? 'Chemin du dossier MyGiga' : 'MyGiga folder path';

  String get browseButton => _fr ? 'Parcourir' : 'Browse';

  String get existingInstallNote => _fr
      ? 'Installation existante détectée — mise à jour propre.'
      : 'Existing installation detected — files will be updated cleanly.';

  String get startMenuShortcutLabel => _fr
      ? 'Créer un raccourci dans le menu Démarrer'
      : 'Create a Start Menu shortcut';

  String get desktopShortcutLabel =>
      _fr ? 'Créer un raccourci sur le Bureau' : 'Create a Desktop shortcut';

  String get launchAfterInstallLabel => _fr
      ? 'Lancer MyGiga après l\'installation'
      : 'Launch MyGiga after installation';

  String get purgeConfigLabel => _fr
      ? 'Supprimer aussi les profils et courbes enregistrés'
      : 'Also delete saved profiles and fan curves';

  String get purgeConfigSubtitle => r'%APPDATA%\MyGiga';

  String get uninstallScopeTitle =>
      _fr ? 'Portée de la désinstallation' : 'Uninstallation scope';

  String get uninstallScopeBody => _fr
      ? 'Supprime les fichiers MyGiga, les raccourcis, la tâche de démarrage \\MyGiga et l\'entrée Applications installées.'
      : 'Removes MyGiga runtime files, shortcuts, the \\MyGiga startup task, and Windows Installed Apps registration.';

  String runningTitle({required bool isUninstall}) {
    if (isUninstall) {
      return _fr ? 'Désinstallation en cours…' : 'Uninstalling MyGiga…';
    }
    return _fr ? 'Installation en cours…' : 'Installing MyGiga…';
  }

  String successTitle({required bool isUninstall}) {
    if (isUninstall) {
      return _fr ? 'Désinstallation terminée' : 'Uninstallation complete';
    }
    return _fr ? 'Installation terminée' : 'Installation complete';
  }

  String get errorTitle => _fr ? 'Échec de l\'opération' : 'Operation failed';
  String get preparingStep => _fr ? 'Préparation…' : 'Preparing…';

  String get cancelButton => _fr ? 'Annuler' : 'Cancel';
  String get installActionButton =>
      _fr ? 'Installer MyGiga' : 'Install MyGiga';
  String get uninstallActionButton =>
      _fr ? 'Désinstaller MyGiga' : 'Uninstall MyGiga';
  String get workingButton => _fr ? 'En cours…' : 'Working…';
  String get finishButton => _fr ? 'Terminer' : 'Finish';
  String get closeButton => _fr ? 'Fermer' : 'Close';
  String get retryButton => _fr ? 'Réessayer' : 'Retry';

  String get invalidFolderMessage => _fr
      ? 'Veuillez choisir un chemin de dossier valide.'
      : 'Please choose a valid folder path.';

  String get startErrorMessage => _fr
      ? 'Impossible de démarrer l\'opération.'
      : 'Failed to start operation.';

  String get alreadyRunningMessage => _fr
      ? 'Une opération est déjà en cours.'
      : 'An operation is already in progress.';

  String get unknownErrorMessage =>
      _fr ? 'Une erreur inattendue est survenue.' : 'An unexpected error occurred.';
}
