// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../../l10n/app_strings.dart';
import '../../models/desktop_action.dart';
import '../../models/desktop_enums.dart';
import '../../models/desktop_snapshot.dart';

/// Appearance (Light/Dark/System, EN/FR) & Zero-Trust Updater card with wrapped error banner.
class AppearanceUpdatesCard extends StatelessWidget {
  const AppearanceUpdatesCard({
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
    final isError = updater.statusKind == 'error';
    final is404 = isError && updater.httpStatus == 404;

    final Color chipBg;
    final Color chipFg;
    if (is404) {
      chipBg = scheme.surfaceContainerHighest;
      chipFg = scheme.onSurfaceVariant;
    } else if (isError) {
      chipBg = scheme.errorContainer;
      chipFg = scheme.onErrorContainer;
    } else if (updater.available != null) {
      chipBg = scheme.primaryContainer;
      chipFg = scheme.onPrimaryContainer;
    } else {
      chipBg = scheme.secondaryContainer;
      chipFg = scheme.onSecondaryContainer;
    }

    return Card(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    AppStrings.tr(
                      lang,
                      'Appearance & Updates',
                      'Apparence & Mises à jour',
                    ),
                    style: Theme.of(context).textTheme.titleMedium,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                const SizedBox(width: 8),
                ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 170),
                  child: Container(
                    padding:
                        const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
                    decoration: BoxDecoration(
                      color: chipBg,
                      borderRadius: BorderRadius.circular(16),
                    ),
                    child: Text(
                      updater.statusSummary,
                      style: Theme.of(context).textTheme.labelMedium?.copyWith(
                            color: chipFg,
                          ),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                ),
              ],
            ),
            if (isError) ...[
              const SizedBox(height: 10),
              _UpdaterErrorBanner(
                key: const Key('updater_error_banner'),
                language: lang,
                appVersion: snapshot.version,
                updater: updater,
              ),
            ],
            const SizedBox(height: 12),
            SizedBox(
              width: double.infinity,
              child: SegmentedButton<ThemePreference>(
                showSelectedIcon: false,
                segments: [
                  ThemePreference.light,
                  ThemePreference.dark,
                  ThemePreference.system,
                ]
                    .map(
                      (t) => ButtonSegment<ThemePreference>(
                        value: t,
                        label: Text(AppStrings.themeLabel(lang, t)),
                      ),
                    )
                    .toList(),
                selected: {snapshot.themePreference},
                onSelectionChanged: (sel) {
                  if (sel.isNotEmpty) {
                    onDispatch(DesktopAction.setTheme(sel.first));
                  }
                },
              ),
            ),
            const SizedBox(height: 10),
            SizedBox(
              width: double.infinity,
              child: SegmentedButton<Language>(
                showSelectedIcon: false,
                segments: const [
                  ButtonSegment<Language>(
                    value: Language.en,
                    label: Text('English'),
                  ),
                  ButtonSegment<Language>(
                    value: Language.fr,
                    label: Text('Français'),
                  ),
                ],
                selected: {lang},
                onSelectionChanged: (sel) {
                  if (sel.isNotEmpty) {
                    onDispatch(DesktopAction.setLanguage(sel.first));
                  }
                },
              ),
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                OutlinedButton.icon(
                  onPressed: updater.checking
                      ? null
                      : () => onDispatch(DesktopAction.updaterCheckNow()),
                  icon: const Icon(Icons.system_update_alt_rounded, size: 18),
                  label: Text(
                    updater.available != null || isError
                        ? AppStrings.tr(lang, 'Check again', 'Revérifier')
                        : AppStrings.tr(
                            lang,
                            'Check for updates',
                            'Vérifier les mises à jour',
                          ),
                  ),
                ),
                if (updater.available != null)
                  FilledButton(
                    onPressed: () =>
                        onDispatch(DesktopAction.updaterOpenDialog(true)),
                    child: Text(
                      AppStrings.tr(
                        lang,
                        'Install v${updater.available!.version}',
                        'Installer v${updater.available!.version}',
                      ),
                    ),
                  ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

class _UpdaterErrorBanner extends StatelessWidget {
  const _UpdaterErrorBanner({
    super.key,
    required this.language,
    required this.appVersion,
    required this.updater,
  });

  final Language language;
  final String appVersion;
  final UpdaterSnapshotDto updater;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final is404 = updater.httpStatus == 404;

    final bg = is404 ? scheme.secondaryContainer : scheme.errorContainer;
    final fg = is404 ? scheme.onSecondaryContainer : scheme.onErrorContainer;
    final icon = is404 ? Icons.cloud_off_rounded : Icons.error_outline_rounded;

    final primaryText = is404
        ? AppStrings.tr(
            language,
            'No update manifest is published on this channel yet (HTTP 404). Running v$appVersion.',
            'Aucun manifeste de mise à jour publié sur ce canal (HTTP 404). Version v$appVersion active.',
          )
        : (updater.errorMessage ?? updater.statusSummary);

    final detailText = updater.errorDetail;

    return Container(
      width: double.infinity,
      padding: const EdgeInsets.all(10),
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(8),
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Icon(icon, size: 18, color: fg),
          const SizedBox(width: 8),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  primaryText,
                  style: Theme.of(context)
                      .textTheme
                      .bodySmall
                      ?.copyWith(color: fg, fontWeight: FontWeight.w500),
                  softWrap: true,
                ),
                if (detailText != null && detailText.isNotEmpty) ...[
                  const SizedBox(height: 4),
                  Text(
                    detailText,
                    style: Theme.of(context).textTheme.labelSmall?.copyWith(
                          color: fg.withValues(alpha: 0.85),
                        ),
                    softWrap: true,
                  ),
                ],
              ],
            ),
          ),
        ],
      ),
    );
  }
}
