/// Modular Material Design 3 cards for the MyGiga Installer & Uninstaller wizard.
library;

// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../bridge/installer_backend.dart';
import '../l10n/installer_strings.dart';

/// Outlined folder selection card with text field and native folder picker button.
class FolderSelectionCard extends StatelessWidget {
  const FolderSelectionCard({
    super.key,
    required this.strings,
    required this.isUninstall,
    required this.hasExistingInstall,
    required this.controller,
    required this.enabled,
    required this.isBrowsing,
    required this.onBrowse,
    required this.onChanged,
  });

  final InstallerStrings strings;
  final bool isUninstall;
  final bool hasExistingInstall;
  final TextEditingController controller;
  final bool enabled;
  final bool isBrowsing;
  final VoidCallback onBrowse;
  final ValueChanged<String> onChanged;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;

    return Card.outlined(
      color: colorScheme.surfaceContainerLow,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(12),
        side: BorderSide(color: colorScheme.outlineVariant),
      ),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Row(
              children: <Widget>[
                Expanded(
                  child: Text(
                    strings.folderTitle(isUninstall: isUninstall),
                    style: textTheme.labelLarge?.copyWith(
                      color: colorScheme.onSurface,
                      fontWeight: FontWeight.w500,
                    ),
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                if (!isUninstall && hasExistingInstall) ...<Widget>[
                  const SizedBox(width: 8),
                  Flexible(
                    child: Text(
                      strings.existingInstallNote,
                      style: textTheme.bodySmall?.copyWith(
                        color: colorScheme.primary,
                      ),
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                ],
              ],
            ),
            const SizedBox(height: 8),
            Row(
              children: <Widget>[
                Expanded(
                  child: TextField(
                    key: const Key('folder_path_field'),
                    controller: controller,
                    enabled: enabled,
                    onChanged: onChanged,
                    style: textTheme.bodyMedium,
                    decoration: InputDecoration(
                      hintText: strings.folderPlaceholder,
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                FilledButton.tonalIcon(
                  key: const Key('browse_folder_button'),
                  onPressed: enabled && !isBrowsing ? onBrowse : null,
                  icon: const Icon(Icons.folder_open_rounded, size: 18),
                  label: Text(strings.browseButton),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// Install configuration card containing the 3 Material 3 `SwitchListTile` rows.
class InstallOptionsCard extends StatelessWidget {
  const InstallOptionsCard({
    super.key,
    required this.strings,
    required this.startMenuShortcut,
    required this.desktopShortcut,
    required this.launchAfterInstall,
    required this.onStartMenuChanged,
    required this.onDesktopChanged,
    required this.onLaunchChanged,
  });

  final InstallerStrings strings;
  final bool startMenuShortcut;
  final bool desktopShortcut;
  final bool launchAfterInstall;
  final ValueChanged<bool> onStartMenuChanged;
  final ValueChanged<bool> onDesktopChanged;
  final ValueChanged<bool> onLaunchChanged;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;

    return Card.outlined(
      color: colorScheme.surfaceContainerLow,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(12),
        side: BorderSide(color: colorScheme.outlineVariant),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          SwitchListTile(
            key: const Key('switch_start_menu'),
            dense: true,
            visualDensity: VisualDensity.compact,
            contentPadding: const EdgeInsets.symmetric(horizontal: 14),
            title: Text(
              strings.startMenuShortcutLabel,
              style: textTheme.bodyMedium,
            ),
            value: startMenuShortcut,
            onChanged: onStartMenuChanged,
          ),
          const Divider(),
          SwitchListTile(
            key: const Key('switch_desktop'),
            dense: true,
            visualDensity: VisualDensity.compact,
            contentPadding: const EdgeInsets.symmetric(horizontal: 14),
            title: Text(
              strings.desktopShortcutLabel,
              style: textTheme.bodyMedium,
            ),
            value: desktopShortcut,
            onChanged: onDesktopChanged,
          ),
          const Divider(),
          SwitchListTile(
            key: const Key('switch_launch_after'),
            dense: true,
            visualDensity: VisualDensity.compact,
            contentPadding: const EdgeInsets.symmetric(horizontal: 14),
            title: Text(
              strings.launchAfterInstallLabel,
              style: textTheme.bodyMedium,
            ),
            value: launchAfterInstall,
            onChanged: onLaunchChanged,
          ),
        ],
      ),
    );
  }
}

/// Uninstall configuration card with config purge toggle and uninstallation scope info card.
class UninstallOptionsCard extends StatelessWidget {
  const UninstallOptionsCard({
    super.key,
    required this.strings,
    required this.purgeConfig,
    required this.onPurgeConfigChanged,
  });

  final InstallerStrings strings;
  final bool purgeConfig;
  final ValueChanged<bool> onPurgeConfigChanged;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;

    return Column(
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        Card.outlined(
          color: colorScheme.surfaceContainerLow,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(12),
            side: BorderSide(color: colorScheme.outlineVariant),
          ),
          child: SwitchListTile(
            key: const Key('switch_purge_config'),
            dense: true,
            visualDensity: VisualDensity.compact,
            contentPadding: const EdgeInsets.symmetric(
              horizontal: 14,
              vertical: 4,
            ),
            title: Text(
              strings.purgeConfigLabel,
              style: textTheme.bodyMedium,
            ),
            subtitle: Text(
              strings.purgeConfigSubtitle,
              style: textTheme.bodySmall?.copyWith(
                color: colorScheme.onSurfaceVariant,
              ),
            ),
            value: purgeConfig,
            onChanged: onPurgeConfigChanged,
          ),
        ),
        const SizedBox(height: 10),
        Card.filled(
          color: colorScheme.surfaceContainer,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(12),
          ),
          child: Padding(
            padding: const EdgeInsets.all(12),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Icon(
                  Icons.info_outline_rounded,
                  size: 18,
                  color: colorScheme.primary,
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Text(
                        strings.uninstallScopeTitle,
                        style: textTheme.labelLarge?.copyWith(
                          color: colorScheme.onSurface,
                          fontWeight: FontWeight.w500,
                        ),
                      ),
                      const SizedBox(height: 4),
                      Text(
                        strings.uninstallScopeBody,
                        style: textTheme.bodySmall?.copyWith(
                          color: colorScheme.onSurfaceVariant,
                        ),
                        softWrap: true,
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

/// Progress and scrollable step-log card shown during running, success, and error phases.
class InstallerProgressCard extends StatelessWidget {
  const InstallerProgressCard({
    super.key,
    required this.strings,
    required this.isUninstall,
    required this.progress,
    required this.scrollController,
  });

  final InstallerStrings strings;
  final bool isUninstall;
  final InstallerProgressSnapshot progress;
  final ScrollController scrollController;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;

    final IconData statusIcon;
    final Color accentColor;
    final String heading;

    switch (progress.phase) {
      case ProgressPhase.success:
        statusIcon = Icons.check_circle_rounded;
        accentColor = colorScheme.primary;
        heading = strings.successTitle(isUninstall: isUninstall);
      case ProgressPhase.error:
        statusIcon = Icons.error_rounded;
        accentColor = colorScheme.error;
        heading = strings.errorTitle;
      case ProgressPhase.running:
      case ProgressPhase.idle:
        statusIcon = Icons.hourglass_top_rounded;
        accentColor = colorScheme.primary;
        heading = strings.runningTitle(isUninstall: isUninstall);
    }

    final int pct = (progress.percent * 100).round().clamp(0, 100);
    final List<String> logLines = progress.steps.isNotEmpty
        ? progress.steps
        : <String>[strings.preparingStep];

    return Card.outlined(
      color: colorScheme.surfaceContainerLow,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(12),
        side: BorderSide(
          color: progress.phase == ProgressPhase.error
              ? colorScheme.error
              : colorScheme.outlineVariant,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Row(
              children: <Widget>[
                Icon(statusIcon, size: 20, color: accentColor),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    heading,
                    style: textTheme.titleSmall?.copyWith(
                      color: colorScheme.onSurface,
                      fontWeight: FontWeight.w500,
                    ),
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                Text(
                  '$pct%',
                  key: const Key('progress_percent_text'),
                  style: textTheme.labelLarge?.copyWith(
                    color: accentColor,
                    fontWeight: FontWeight.w500,
                  ),
                ),
              ],
            ),
            const SizedBox(height: 8),
            ClipRRect(
              borderRadius: BorderRadius.circular(4),
              child: LinearProgressIndicator(
                key: const Key('installer_progress_bar'),
                value: progress.percent,
                color: accentColor,
                backgroundColor: colorScheme.surfaceContainerHighest,
                minHeight: 6,
              ),
            ),
            if (progress.phase == ProgressPhase.success &&
                progress.summary != null &&
                progress.summary!.isNotEmpty) ...<Widget>[
              const SizedBox(height: 8),
              Text(
                progress.summary!,
                style: textTheme.bodySmall?.copyWith(
                  color: colorScheme.onSurface,
                  fontWeight: FontWeight.w500,
                ),
                softWrap: true,
              ),
            ],
            if (progress.phase == ProgressPhase.error &&
                progress.error != null &&
                progress.error!.isNotEmpty) ...<Widget>[
              const SizedBox(height: 8),
              Container(
                width: double.infinity,
                padding: const EdgeInsets.all(8),
                decoration: BoxDecoration(
                  color: colorScheme.errorContainer,
                  borderRadius: BorderRadius.circular(8),
                ),
                child: Text(
                  progress.error!,
                  key: const Key('progress_error_banner'),
                  style: textTheme.bodySmall?.copyWith(
                    color: colorScheme.onErrorContainer,
                  ),
                  softWrap: true,
                ),
              ),
            ],
            const SizedBox(height: 8),
            Expanded(
              child: Container(
                width: double.infinity,
                padding: const EdgeInsets.all(8),
                decoration: BoxDecoration(
                  color: colorScheme.surface,
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(color: colorScheme.outlineVariant),
                ),
                child: ListView.builder(
                  key: const Key('progress_steps_list'),
                  controller: scrollController,
                  itemCount: logLines.length,
                  itemBuilder: (BuildContext context, int index) {
                    return Padding(
                      padding: const EdgeInsets.symmetric(vertical: 2),
                      child: Text(
                        logLines[index],
                        style: textTheme.bodySmall?.copyWith(
                          color: colorScheme.onSurfaceVariant,
                        ),
                        softWrap: true,
                      ),
                    );
                  },
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
