// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../l10n/app_strings.dart';
import '../models/desktop_action.dart';
import '../models/desktop_enums.dart';
import '../models/desktop_snapshot.dart';
import '../state/desktop_controller.dart';
import 'modals/update_dialog.dart';
import 'modals/update_screen.dart';
import 'views/cooling_view.dart';
import 'views/drivers_view.dart';
import 'views/home_view.dart';
import 'views/overclocking_view.dart';
import 'views/system_view.dart';

/// Main Material Design 3 window shell: 80dp `NavigationRail`, 64dp Top Bar, warning banner,
/// active tab view, SnackBar status notifications, and Zero-Trust updater modals.
class DesktopShell extends StatefulWidget {
  const DesktopShell({
    super.key,
    required this.controller,
  });

  final DesktopController controller;

  @override
  State<DesktopShell> createState() => _DesktopShellState();
}

class _DesktopShellState extends State<DesktopShell> {
  @override
  void initState() {
    super.initState();
    widget.controller.onStatusToast = _showStatusSnackBar;
  }

  @override
  void didUpdateWidget(covariant DesktopShell oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.onStatusToast = null;
      widget.controller.onStatusToast = _showStatusSnackBar;
    }
  }

  @override
  void dispose() {
    widget.controller.onStatusToast = null;
    super.dispose();
  }

  void _showStatusSnackBar(String message, bool isWarn) {
    if (!mounted || isWarn || message.isEmpty) return;
    final messenger = ScaffoldMessenger.maybeOf(context);
    if (messenger == null) return;
    messenger.hideCurrentSnackBar();
    messenger.showSnackBar(
      SnackBar(
        content: Text(message),
        duration: const Duration(seconds: 3),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: widget.controller,
      builder: (context, _) {
        final snap = widget.controller.snapshot;
        final lang = snap.language;
        final scheme = Theme.of(context).colorScheme;
        final updater = snap.updater;

        return Stack(
          children: [
            Scaffold(
              body: Row(
                children: [
                  SizedBox(
                    width: 80,
                    child: NavigationRail(
                      selectedIndex: snap.activeTab.index,
                      labelType: NavigationRailLabelType.all,
                      onDestinationSelected: (idx) {
                        widget.controller.dispatch(
                          DesktopAction.setTab(NavTab.values[idx]),
                        );
                      },
                      leading: Padding(
                        padding: const EdgeInsets.only(top: 12, bottom: 12),
                        child: Column(
                          children: [
                            Container(
                              width: 44,
                              height: 44,
                              padding: const EdgeInsets.all(6),
                              decoration: BoxDecoration(
                                color: scheme.surfaceContainerHigh,
                                borderRadius: BorderRadius.circular(12),
                                border:
                                    Border.all(color: scheme.outlineVariant),
                              ),
                              child: Image.asset(
                                'assets/logo.png',
                                fit: BoxFit.contain,
                              ),
                            ),
                            const SizedBox(height: 6),
                            Text(
                              'MyGiga',
                              style: Theme.of(context)
                                  .textTheme
                                  .labelMedium
                                  ?.copyWith(fontWeight: FontWeight.w500),
                            ),
                          ],
                        ),
                      ),
                      trailing: Expanded(
                        child: Align(
                          alignment: Alignment.bottomCenter,
                          child: Padding(
                            padding: const EdgeInsets.only(bottom: 12),
                            child: Text(
                              'v${snap.version}',
                              style: Theme.of(context)
                                  .textTheme
                                  .labelSmall
                                  ?.copyWith(color: scheme.onSurfaceVariant),
                            ),
                          ),
                        ),
                      ),
                      destinations: [
                        NavigationRailDestination(
                          icon: const Icon(Icons.home_outlined),
                          selectedIcon: const Icon(Icons.home_rounded),
                          label: Text(AppStrings.navLabel(lang, NavTab.accueil)),
                        ),
                        NavigationRailDestination(
                          icon: const Icon(Icons.air_outlined),
                          selectedIcon: const Icon(Icons.air_rounded),
                          label: Text(
                              AppStrings.navLabel(lang, NavTab.ventilation)),
                        ),
                        NavigationRailDestination(
                          icon: const Icon(Icons.speed_outlined),
                          selectedIcon: const Icon(Icons.speed_rounded),
                          label: Text(
                              AppStrings.navLabel(lang, NavTab.overclocking)),
                        ),
                        NavigationRailDestination(
                          icon: const Icon(Icons.system_update_alt_outlined),
                          selectedIcon:
                              const Icon(Icons.system_update_alt_rounded),
                          label:
                              Text(AppStrings.navLabel(lang, NavTab.pilotes)),
                        ),
                        NavigationRailDestination(
                          icon: const Icon(Icons.tune_outlined),
                          selectedIcon: const Icon(Icons.tune_rounded),
                          label:
                              Text(AppStrings.navLabel(lang, NavTab.systeme)),
                        ),
                      ],
                    ),
                  ),
                  const VerticalDivider(width: 1),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        _TopAppBar(
                          snapshot: snap,
                          onDispatch: widget.controller.dispatch,
                        ),
                        const Divider(height: 1),
                        if (snap.statusIsWarn && snap.statusMsg.isNotEmpty)
                          Padding(
                            padding: const EdgeInsets.fromLTRB(16, 12, 16, 0),
                            child: Container(
                              width: double.infinity,
                              padding: const EdgeInsets.symmetric(
                                  horizontal: 12, vertical: 10),
                              decoration: BoxDecoration(
                                color: scheme.errorContainer,
                                borderRadius: BorderRadius.circular(10),
                              ),
                              child: Row(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Icon(
                                    Icons.warning_amber_rounded,
                                    size: 18,
                                    color: scheme.onErrorContainer,
                                  ),
                                  const SizedBox(width: 8),
                                  Expanded(
                                    child: Text(
                                      snap.statusMsg,
                                      style: Theme.of(context)
                                          .textTheme
                                          .bodySmall
                                          ?.copyWith(
                                              color: scheme.onErrorContainer),
                                      softWrap: true,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          ),
                        Expanded(
                          child: Padding(
                            padding: const EdgeInsets.all(16),
                            child: _buildActiveView(snap),
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
            if (updater.dialogOpen &&
                updater.available != null &&
                !updater.installOverlay.installing) ...[
              const ModalBarrier(dismissible: false, color: Colors.black54),
              Center(
                child: UpdateDialog(
                  snapshot: snap,
                  onDispatch: widget.controller.dispatch,
                ),
              ),
            ],
            if (updater.installOverlay.installing)
              Positioned.fill(
                child: Material(
                  color: Colors.transparent,
                  child: UpdateScreen(
                    snapshot: snap,
                    onStartDrag: widget.controller.startWindowDrag,
                  ),
                ),
              ),
          ],
        );
      },
    );
  }

  Widget _buildActiveView(DesktopSnapshot snap) {
    switch (snap.activeTab) {
      case NavTab.accueil:
        return HomeView(
            snapshot: snap, onDispatch: widget.controller.dispatch);
      case NavTab.ventilation:
        return CoolingView(
            snapshot: snap, onDispatch: widget.controller.dispatch);
      case NavTab.overclocking:
        return OverclockingView(
            snapshot: snap, onDispatch: widget.controller.dispatch);
      case NavTab.pilotes:
        return DriversView(
            snapshot: snap, onDispatch: widget.controller.dispatch);
      case NavTab.systeme:
        return SystemView(
            snapshot: snap, onDispatch: widget.controller.dispatch);
    }
  }
}

class _TopAppBar extends StatelessWidget {
  const _TopAppBar({
    required this.snapshot,
    required this.onDispatch,
  });

  final DesktopSnapshot snapshot;
  final void Function(DesktopAction action) onDispatch;

  @override
  Widget build(BuildContext context) {
    final lang = snapshot.language;
    final scheme = Theme.of(context).colorScheme;
    final avail = snapshot.updater.available;

    final themeIcon = switch (snapshot.themePreference) {
      ThemePreference.light => Icons.light_mode_rounded,
      ThemePreference.dark => Icons.dark_mode_rounded,
      ThemePreference.system => Icons.brightness_auto_rounded,
    };

    return Container(
      constraints: const BoxConstraints(minHeight: 64),
      color: scheme.surface,
      padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
      child: Row(
        children: [
          Expanded(
            flex: 3,
            child: Column(
              mainAxisAlignment: MainAxisAlignment.center,
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(
                  AppStrings.pageTitle(lang, snapshot.activeTab),
                  style: Theme.of(context).textTheme.titleLarge,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
                Text(
                  snapshot.headerBadge,
                  style: Theme.of(context).textTheme.bodySmall?.copyWith(
                        color: scheme.onSurfaceVariant,
                      ),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ],
            ),
          ),
          const SizedBox(width: 8),
          Flexible(
            flex: 5,
            child: Align(
              alignment: Alignment.centerRight,
              child: Wrap(
                spacing: 6,
                runSpacing: 6,
                alignment: WrapAlignment.end,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  if (avail != null)
                    FilledButton.tonalIcon(
                      style: FilledButton.styleFrom(
                        visualDensity: VisualDensity.compact,
                        padding: const EdgeInsets.symmetric(horizontal: 10),
                      ),
                      onPressed: () =>
                          onDispatch(DesktopAction.updaterOpenDialog(true)),
                      icon: const Icon(Icons.system_update_alt_rounded,
                          size: 16),
                      label: Text('Update v${avail.version}'),
                    ),
                  Chip(
                    visualDensity: VisualDensity.compact,
                    avatar: Icon(
                      snapshot.telemetry.onAc
                          ? Icons.power_rounded
                          : Icons.battery_std_rounded,
                      size: 16,
                      color: scheme.primary,
                    ),
                    label: Text(
                      '${snapshot.telemetry.powerPillText} • ${snapshot.telemetry.hw.batteryPercent ?? '--'}%',
                    ),
                  ),
                  OutlinedButton(
                    style: OutlinedButton.styleFrom(
                      minimumSize: const Size(44, 34),
                      padding: const EdgeInsets.symmetric(horizontal: 8),
                      visualDensity: VisualDensity.compact,
                    ),
                    onPressed: () =>
                        onDispatch(DesktopAction.toggleLanguage()),
                    child: Text(lang.code),
                  ),
                  IconButton.filledTonal(
                    visualDensity: VisualDensity.compact,
                    tooltip:
                        AppStrings.themeLabel(lang, snapshot.themePreference),
                    onPressed: () => onDispatch(DesktopAction.cycleTheme()),
                    icon: Icon(themeIcon, size: 20),
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}
