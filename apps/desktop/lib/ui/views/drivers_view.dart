// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../../l10n/app_strings.dart';
import '../../models/desktop_action.dart';
import '../../models/desktop_enums.dart';
import '../../models/desktop_snapshot.dart';

/// Signed Driver Inventory & WHQL/Vendor Update view.
class DriversView extends StatelessWidget {
  const DriversView({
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
    final drv = snapshot.drivers;
    final inv = drv.inventory;
    final drivers = inv?.drivers ?? const <InstalledDriverInfoDto>[];
    final prog = drv.installProgress;

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                LayoutBuilder(
                  builder: (context, constraints) {
                    final infoCol = Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          AppStrings.tr(
                            lang,
                            '${drivers.length} detected components • BIOS ${inv?.biosVersion ?? '--'}',
                            '${drivers.length} composants détectés • BIOS ${inv?.biosVersion ?? '--'}',
                          ),
                          style: Theme.of(context).textTheme.titleMedium,
                          softWrap: true,
                        ),
                        const SizedBox(height: 4),
                        Text(
                          prog.isInstalling ? prog.statusFr : drv.summaryText,
                          style: Theme.of(context)
                              .textTheme
                              .bodySmall
                              ?.copyWith(color: scheme.onSurfaceVariant),
                          softWrap: true,
                        ),
                      ],
                    );

                    final checkBtn = FilledButton.icon(
                      onPressed: drv.checking
                          ? null
                          : () =>
                              onDispatch(DesktopAction.checkDriverUpdates()),
                      icon: const Icon(Icons.refresh_rounded, size: 18),
                      label: Text(
                        AppStrings.tr(
                          lang,
                          'Check for updates',
                          'Rechercher les mises à jour',
                        ),
                      ),
                    );

                    if (constraints.maxWidth >= 560) {
                      return Row(
                        crossAxisAlignment: CrossAxisAlignment.center,
                        children: [
                          Expanded(child: infoCol),
                          const SizedBox(width: 12),
                          checkBtn,
                        ],
                      );
                    }
                    return Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        infoCol,
                        const SizedBox(height: 10),
                        checkBtn,
                      ],
                    );
                  },
                ),
                const SizedBox(height: 12),
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    OutlinedButton.icon(
                      onPressed: () => onDispatch(
                          DesktopAction.openUrl(drv.supportUrls.gigabyte)),
                      icon: const Icon(Icons.open_in_new_rounded, size: 16),
                      label: const Text('Gigabyte A16 Support'),
                    ),
                    OutlinedButton.icon(
                      onPressed: () => onDispatch(
                          DesktopAction.openUrl(drv.supportUrls.nvidia)),
                      icon: const Icon(Icons.open_in_new_rounded, size: 16),
                      label: const Text('NVIDIA RTX Drivers'),
                    ),
                    OutlinedButton.icon(
                      onPressed: () => onDispatch(
                          DesktopAction.openUrl(drv.supportUrls.intel)),
                      icon: const Icon(Icons.open_in_new_rounded, size: 16),
                      label: const Text('Intel Download Center'),
                    ),
                  ],
                ),
                if (drv.checking || prog.isInstalling) ...[
                  const SizedBox(height: 12),
                  LinearProgressIndicator(
                    value: prog.isInstalling
                        ? (prog.percent / 100.0).clamp(0.0, 1.0)
                        : null,
                  ),
                ],
              ],
            ),
          ),
        ),
        const SizedBox(height: 12),
        Expanded(
          child: Card(
            child: drivers.isEmpty
                ? Center(
                    child: Text(
                      AppStrings.tr(
                        lang,
                        'Scanning signed system drivers...',
                        'Analyse des pilotes système signés...',
                      ),
                      style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                            color: scheme.onSurfaceVariant,
                          ),
                    ),
                  )
                : ListView.separated(
                    padding: const EdgeInsets.symmetric(vertical: 6),
                    itemCount: drivers.length,
                    separatorBuilder: (context, index) => const Divider(),
                    itemBuilder: (context, index) {
                      final item = drivers[index];
                      return _DriverRow(
                        language: lang,
                        item: item,
                        busy: prog.isInstalling,
                        onInstall: item.updateCandidateRaw != null
                            ? () => onDispatch(DesktopAction.installDriver(
                                item.updateCandidateRaw!))
                            : null,
                        onOpenSupport: () => onDispatch(
                            DesktopAction.openUrl(item.officialSupportUrl)),
                      );
                    },
                  ),
          ),
        ),
      ],
    );
  }
}

class _DriverRow extends StatelessWidget {
  const _DriverRow({
    required this.language,
    required this.item,
    required this.busy,
    required this.onInstall,
    required this.onOpenSupport,
  });

  final Language language;
  final InstalledDriverInfoDto item;
  final bool busy;
  final VoidCallback? onInstall;
  final VoidCallback onOpenSupport;

  IconData _categoryIcon(String cat) {
    switch (cat) {
      case 'DiscreteGpu':
      case 'IntegratedGpu':
        return Icons.videogame_asset_rounded;
      case 'Wireless':
        return Icons.wifi_rounded;
      case 'Bluetooth':
        return Icons.bluetooth_rounded;
      case 'Ethernet':
        return Icons.lan_rounded;
      case 'Audio':
        return Icons.volume_up_rounded;
      case 'Storage':
        return Icons.storage_rounded;
      case 'BiosFirmware':
        return Icons.memory_rounded;
      default:
        return Icons.developer_board_rounded;
    }
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final catLabel = AppStrings.driverCategoryLabel(language, item.category);
    final metaLine = [
      catLabel,
      'v${item.version}',
      if (item.driverDate.isNotEmpty) item.driverDate,
      if (item.isSigned) 'WHQL',
    ].join(' • ');

    final statusChip = Chip(
      visualDensity: VisualDensity.compact,
      backgroundColor: item.updateAvailable
          ? scheme.primaryContainer
          : scheme.surfaceContainerHigh,
      label: Text(
        item.updateAvailable
            ? AppStrings.tr(
                language,
                'Update ${item.availableVersion ?? ''}'.trim(),
                'MàJ ${item.availableVersion ?? ''}'.trim(),
              )
            : AppStrings.tr(language, 'Up to date', 'À jour'),
      ),
    );

    final Widget actionWidget = item.updateAvailable && onInstall != null
        ? FilledButton.tonal(
            onPressed: busy ? null : onInstall,
            child: Text(
              AppStrings.tr(
                language,
                'Download & Install',
                'Télécharger & Installer',
              ),
            ),
          )
        : IconButton(
            tooltip: AppStrings.tr(
                language, 'Official support page', 'Support officiel'),
            onPressed:
                item.officialSupportUrl.isNotEmpty ? onOpenSupport : null,
            icon: const Icon(Icons.open_in_new_rounded, size: 20),
          );

    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
      child: LayoutBuilder(
        builder: (context, constraints) {
          final textScale = MediaQuery.textScalerOf(context).scale(1.0);
          final compactThreshold = item.updateAvailable ? 780.0 : 540.0;
          final useCompact =
              constraints.maxWidth < compactThreshold || textScale > 1.1;

          return Row(
            crossAxisAlignment: CrossAxisAlignment.center,
            children: [
              Container(
                width: 40,
                height: 40,
                decoration: BoxDecoration(
                  color: scheme.secondaryContainer,
                  borderRadius: BorderRadius.circular(10),
                ),
                child: Icon(
                  _categoryIcon(item.category),
                  color: scheme.onSecondaryContainer,
                  size: 20,
                ),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      item.deviceName,
                      style: Theme.of(context).textTheme.bodyLarge,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                    const SizedBox(height: 2),
                    Text(
                      metaLine,
                      style: Theme.of(context).textTheme.bodySmall?.copyWith(
                            color: scheme.onSurfaceVariant,
                          ),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                    if (useCompact) ...[
                      const SizedBox(height: 8),
                      Wrap(
                        spacing: 8,
                        runSpacing: 6,
                        crossAxisAlignment: WrapCrossAlignment.center,
                        children: [statusChip, actionWidget],
                      ),
                    ],
                  ],
                ),
              ),
              if (!useCompact) ...[
                const SizedBox(width: 8),
                statusChip,
                const SizedBox(width: 8),
                actionWidget,
              ],
            ],
          );
        },
      ),
    );
  }
}
