// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../../l10n/app_strings.dart';
import '../../models/desktop_action.dart';
import '../../models/desktop_enums.dart';
import '../../models/desktop_snapshot.dart';

/// Material Design 3 modal update prompt with release notes, postpone chips, and auto-install switch.
class UpdateDialog extends StatelessWidget {
  const UpdateDialog({
    super.key,
    required this.snapshot,
    required this.onDispatch,
  });

  final DesktopSnapshot snapshot;
  final void Function(DesktopAction action) onDispatch;

  @override
  Widget build(BuildContext context) {
    final lang = snapshot.language;
    final scheme = Theme.of(context).colorScheme;
    final updater = snapshot.updater;
    final avail = updater.available;
    if (avail == null) return const SizedBox.shrink();

    final channelLabel = switch (updater.channel) {
      ReleaseChannel.release => 'Stable',
      ReleaseChannel.ptb => 'PTB',
      ReleaseChannel.canary => 'Canary',
    };

    return AlertDialog(
      scrollable: true,
      titlePadding: const EdgeInsets.fromLTRB(20, 20, 20, 8),
      contentPadding: const EdgeInsets.fromLTRB(20, 6, 20, 12),
      actionsPadding: const EdgeInsets.fromLTRB(20, 0, 20, 16),
      title: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Wrap(
            spacing: 8,
            runSpacing: 4,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Chip(
                visualDensity: VisualDensity.compact,
                backgroundColor: scheme.primaryContainer,
                labelStyle: TextStyle(color: scheme.onPrimaryContainer),
                avatar: Icon(
                  Icons.verified_user_rounded,
                  size: 16,
                  color: scheme.onPrimaryContainer,
                ),
                label: Text('Minisign ED • $channelLabel'),
              ),
              if (avail.pubDate != null && avail.pubDate!.isNotEmpty)
                Text(
                  avail.pubDate!,
                  style: Theme.of(context).textTheme.labelMedium?.copyWith(
                        color: scheme.onSurfaceVariant,
                      ),
                ),
            ],
          ),
          const SizedBox(height: 10),
          Text(
            AppStrings.tr(
              lang,
              'Update available: v${snapshot.version} → v${avail.version}',
              'Mise à jour disponible : v${snapshot.version} → v${avail.version}',
            ),
          ),
        ],
      ),
      content: SizedBox(
        width: 480,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Container(
              width: double.infinity,
              constraints: const BoxConstraints(maxHeight: 130),
              padding: const EdgeInsets.all(12),
              decoration: BoxDecoration(
                color: scheme.surfaceContainerLow,
                borderRadius: BorderRadius.circular(12),
                border: Border.all(color: scheme.outlineVariant),
              ),
              child: SingleChildScrollView(
                child: Text(
                  avail.notes.trim().isEmpty
                      ? AppStrings.tr(
                          lang,
                          'Signed release ready for verification and atomic installation.',
                          'Version signée prête pour vérification et installation atomique.',
                        )
                      : avail.notes.trim(),
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
            ),
            const SizedBox(height: 14),
            Text(
              AppStrings.tr(lang, 'Remind me later', 'Me le rappeler plus tard'),
              style: Theme.of(context).textTheme.labelLarge,
            ),
            const SizedBox(height: 8),
            Wrap(
              spacing: 8,
              runSpacing: 6,
              children: PostponeMode.values
                  .map(
                    (mode) => ChoiceChip(
                      label: Text(AppStrings.postponeLabel(lang, mode)),
                      selected: updater.selectedPostpone == mode,
                      onSelected: (_) => onDispatch(
                          DesktopAction.updaterSetPostponeMode(mode)),
                    ),
                  )
                  .toList(),
            ),
            const SizedBox(height: 10),
            Row(
              children: [
                Expanded(
                  child: Text(
                    AppStrings.tr(
                      lang,
                      'Install automatically when due',
                      'Installer automatiquement à échéance',
                    ),
                    style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                          color: updater.selectedPostpone.supportsAutoInstallOnDue
                              ? scheme.onSurface
                              : scheme.onSurfaceVariant,
                        ),
                  ),
                ),
                Switch(
                  value: updater.autoInstallOnDue,
                  onChanged: updater.selectedPostpone.supportsAutoInstallOnDue
                      ? (v) =>
                          onDispatch(DesktopAction.updaterSetAutoInstall(v))
                      : null,
                ),
              ],
            ),
          ],
        ),
      ),
      actions: [
        OutlinedButton(
          onPressed: () => onDispatch(DesktopAction.updaterPostpone()),
          child: Text(AppStrings.tr(lang, 'Later', 'Plus tard')),
        ),
        FilledButton(
          onPressed: () => onDispatch(DesktopAction.updaterStartInstall()),
          child: Text(AppStrings.tr(lang, 'Update now', 'Mettre à jour')),
        ),
      ],
    );
  }
}
