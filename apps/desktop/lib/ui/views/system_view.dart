// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../../l10n/app_strings.dart';
import '../../models/desktop_action.dart';
import '../../models/desktop_snapshot.dart';
import '../widgets/appearance_updates_card.dart';
import '../widgets/rgb_keyboard_card.dart';

/// System & RGB Keyboard view with strict 2x2 column containment and wrapped HTTP 404/error banner.
class SystemView extends StatelessWidget {
  const SystemView({
    super.key,
    required this.snapshot,
    required this.onDispatch,
  });

  final DesktopSnapshot snapshot;
  final void Function(DesktopAction action) onDispatch;

  @override
  Widget build(BuildContext context) {
    final rgbCard = KeyedSubtree(
      key: const Key('system_card_rgb'),
      child: RgbKeyboardCard(snapshot: snapshot, onDispatch: onDispatch),
    );
    final gimateCard = KeyedSubtree(
      key: const Key('system_card_gimate'),
      child: _GimateCard(snapshot: snapshot, onDispatch: onDispatch),
    );
    final memoryCard = KeyedSubtree(
      key: const Key('system_card_memory'),
      child: _MemoryStartupCard(snapshot: snapshot, onDispatch: onDispatch),
    );
    final updatesCard = KeyedSubtree(
      key: const Key('system_card_updates'),
      child: AppearanceUpdatesCard(snapshot: snapshot, onDispatch: onDispatch),
    );

    return SingleChildScrollView(
      child: LayoutBuilder(
        builder: (context, constraints) {
          if (constraints.maxWidth >= 680) {
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Expanded(flex: 1, child: rgbCard),
                    const SizedBox(width: 12),
                    Expanded(flex: 1, child: gimateCard),
                  ],
                ),
                const SizedBox(height: 12),
                Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Expanded(flex: 1, child: memoryCard),
                    const SizedBox(width: 12),
                    Expanded(flex: 1, child: updatesCard),
                  ],
                ),
              ],
            );
          }

          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              rgbCard,
              const SizedBox(height: 12),
              gimateCard,
              const SizedBox(height: 12),
              memoryCard,
              const SizedBox(height: 12),
              updatesCard,
            ],
          );
        },
      ),
    );
  }
}

class _GimateCard extends StatelessWidget {
  const _GimateCard({
    required this.snapshot,
    required this.onDispatch,
  });

  final DesktopSnapshot snapshot;
  final void Function(DesktopAction action) onDispatch;

  @override
  Widget build(BuildContext context) {
    final lang = snapshot.language;
    final scheme = Theme.of(context).colorScheme;
    final audit = snapshot.system.gimateAudit;
    final busy = snapshot.system.gimateAuditBusy;

    final String chipLabel;
    final Color chipBg;
    if (busy || audit == null) {
      chipLabel = AppStrings.tr(lang, 'Checking…', 'Analyse…');
      chipBg = scheme.surfaceContainerHigh;
    } else if (audit.runningProcessesCount == 0 &&
        audit.activeServicesCount == 0) {
      chipLabel = AppStrings.tr(lang, 'Disabled', 'Désactivé');
      chipBg = scheme.secondaryContainer;
    } else {
      chipLabel = AppStrings.tr(lang, 'Active', 'Actif');
      chipBg = scheme.errorContainer;
    }

    final summaryText = audit == null
        ? AppStrings.tr(
            lang,
            'Scanning Gigabyte GiMATE services and taskbar pin vectors…',
            'Analyse des services Gigabyte GiMATE et des vecteurs d\'épinglage…',
          )
        : AppStrings.tr(
            lang,
            '${audit.runningProcessesCount} active process(es) (${audit.totalRamMb.toStringAsFixed(0)} MB RAM) • ${audit.activeServicesCount}/${audit.totalServicesCount} services • ${audit.autopinSourcesSummary.length} pin source(s).',
            '${audit.runningProcessesCount} processus actif(s) (${audit.totalRamMb.toStringAsFixed(0)} Mo RAM) • ${audit.activeServicesCount}/${audit.totalServicesCount} services • ${audit.autopinSourcesSummary.length} source(s) d\'épinglage.',
          );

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
                      'Gigabyte Services (GiMATE)',
                      'Services Gigabyte (GiMATE)',
                    ),
                    style: Theme.of(context).textTheme.titleMedium,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                Chip(
                  visualDensity: VisualDensity.compact,
                  backgroundColor: chipBg,
                  label: Text(chipLabel),
                ),
                IconButton(
                  tooltip: AppStrings.tr(lang, 'Refresh', 'Actualiser'),
                  onPressed: busy
                      ? null
                      : () => onDispatch(DesktopAction.refreshGimateAudit()),
                  icon: const Icon(Icons.refresh_rounded, size: 18),
                ),
              ],
            ),
            const SizedBox(height: 8),
            Text(
              summaryText,
              style: Theme.of(context).textTheme.bodySmall?.copyWith(
                    color: scheme.onSurfaceVariant,
                  ),
              softWrap: true,
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                FilledButton.tonal(
                  onPressed: () => onDispatch(DesktopAction.disableGimate()),
                  child: Text(
                    AppStrings.tr(lang, 'Disable GiMATE', 'Désactiver GiMATE'),
                  ),
                ),
                OutlinedButton(
                  onPressed: () => onDispatch(DesktopAction.restoreGimate()),
                  child: Text(AppStrings.tr(lang, 'Restore', 'Restaurer')),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

class _MemoryStartupCard extends StatelessWidget {
  const _MemoryStartupCard({
    required this.snapshot,
    required this.onDispatch,
  });

  final DesktopSnapshot snapshot;
  final void Function(DesktopAction action) onDispatch;

  @override
  Widget build(BuildContext context) {
    final lang = snapshot.language;
    final scheme = Theme.of(context).colorScheme;
    final freedMb = snapshot.system.lastRamFreedMb;
    final startup = snapshot.system.startupStatus;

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
                      'Memory & Startup',
                      'Mémoire & Démarrage',
                    ),
                    style: Theme.of(context).textTheme.titleMedium,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                if (freedMb != null)
                  Chip(
                    visualDensity: VisualDensity.compact,
                    backgroundColor: scheme.tertiaryContainer,
                    label: Text(
                      AppStrings.tr(
                        lang,
                        '$freedMb MB freed',
                        '$freedMb Mo libérés',
                      ),
                    ),
                  ),
              ],
            ),
            const SizedBox(height: 12),
            SizedBox(
              width: double.infinity,
              child: FilledButton.tonalIcon(
                onPressed: () => onDispatch(DesktopAction.runGamingBoost()),
                icon: const Icon(Icons.cleaning_services_rounded, size: 18),
                label: Text(
                  AppStrings.tr(
                    lang,
                    'Gaming Boost (Free RAM)',
                    'Boost Gaming (Libérer RAM)',
                  ),
                ),
              ),
            ),
            const SizedBox(height: 12),
            Row(
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        AppStrings.tr(
                          lang,
                          'Start with Windows',
                          'Démarrer avec Windows',
                        ),
                        style: Theme.of(context).textTheme.bodyMedium,
                        softWrap: true,
                      ),
                      const SizedBox(height: 2),
                      Text(
                        snapshot.system.startupMethodLabel,
                        style: Theme.of(context).textTheme.bodySmall?.copyWith(
                              color: scheme.onSurfaceVariant,
                            ),
                        softWrap: true,
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: 8),
                Switch(
                  value: startup.enabled,
                  onChanged: (v) =>
                      onDispatch(DesktopAction.setWindowsStartup(v)),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
