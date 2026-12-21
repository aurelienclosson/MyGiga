import 'dart:math' as math;

// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../../l10n/app_strings.dart';
import '../../models/desktop_snapshot.dart';

/// Fullscreen `#050507` Zero-Trust updater overlay with draggable 36dp top strip and orbital ring.
class UpdateScreen extends StatefulWidget {
  const UpdateScreen({
    super.key,
    required this.snapshot,
    required this.onStartDrag,
  });

  final DesktopSnapshot snapshot;
  final VoidCallback onStartDrag;

  @override
  State<UpdateScreen> createState() => _UpdateScreenState();
}

class _UpdateScreenState extends State<UpdateScreen>
    with SingleTickerProviderStateMixin {
  late final AnimationController _spinCtrl;

  @override
  void initState() {
    super.initState();
    _spinCtrl = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 1600),
    )..repeat();
  }

  @override
  void dispose() {
    _spinCtrl.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final lang = widget.snapshot.language;
    final overlay = widget.snapshot.updater.installOverlay;
    final double? progress = overlay.stage == 'downloading'
        ? (overlay.percent / 100.0).clamp(0.0, 1.0)
        : null;

    final gotMb = (overlay.gotBytes / (1024 * 1024)).toStringAsFixed(1);
    final totalMb = (overlay.totalBytes / (1024 * 1024)).toStringAsFixed(1);

    return ColoredBox(
      color: const Color(0xFF050507),
      child: Column(
        children: [
          GestureDetector(
            key: const Key('update_screen_drag_strip'),
            behavior: HitTestBehavior.opaque,
            onPanStart: (_) => widget.onStartDrag(),
            child: const SizedBox(
              height: 36,
              width: double.infinity,
            ),
          ),
          Expanded(
            child: Center(
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 420),
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 24),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      SizedBox(
                        width: 96,
                        height: 96,
                        child: Stack(
                          alignment: Alignment.center,
                          children: [
                            AnimatedBuilder(
                              animation: _spinCtrl,
                              builder: (context, _) {
                                return CustomPaint(
                                  size: const Size(96, 96),
                                  painter: _OrbitalRingPainter(
                                    angle: _spinCtrl.value * 2 * math.pi,
                                  ),
                                );
                              },
                            ),
                            Container(
                              width: 56,
                              height: 56,
                              padding: const EdgeInsets.all(8),
                              decoration: BoxDecoration(
                                color: const Color(0xFF1D1714),
                                borderRadius: BorderRadius.circular(14),
                                border: Border.all(
                                  color: const Color(0xFF51443C),
                                ),
                              ),
                              child: Image.asset(
                                'assets/logo.png',
                                fit: BoxFit.contain,
                              ),
                            ),
                          ],
                        ),
                      ),
                      const SizedBox(height: 24),
                      Text(
                        AppStrings.tr(
                          lang,
                          'Updating MyGiga to v${overlay.targetVersion}',
                          'Mise à jour de MyGiga vers v${overlay.targetVersion}',
                        ),
                        textAlign: TextAlign.center,
                        style: const TextStyle(
                          fontFamily: 'Roboto',
                          fontSize: 20,
                          fontWeight: FontWeight.w500,
                          color: Color(0xFFEDE0DA),
                        ),
                      ),
                      const SizedBox(height: 20),
                      ClipRRect(
                        borderRadius: BorderRadius.circular(4),
                        child: LinearProgressIndicator(
                          value: progress,
                          minHeight: 6,
                          color: const Color(0xFFE5BFA0),
                          backgroundColor: const Color(0xFF2F2621),
                        ),
                      ),
                      const SizedBox(height: 12),
                      Text(
                        overlay.stageLabel,
                        textAlign: TextAlign.center,
                        style: const TextStyle(
                          fontFamily: 'Roboto',
                          fontSize: 13,
                          color: Color(0xFFD4C3B8),
                        ),
                      ),
                      if (overlay.totalBytes > 0) ...[
                        const SizedBox(height: 6),
                        Text(
                          '$gotMb MB / $totalMb MB',
                          style: const TextStyle(
                            fontFamily: 'Roboto',
                            fontSize: 12,
                            color: Color(0xFF9D8E84),
                          ),
                        ),
                      ],
                    ],
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _OrbitalRingPainter extends CustomPainter {
  const _OrbitalRingPainter({required this.angle});

  final double angle;

  @override
  void paint(Canvas canvas, Size size) {
    final center = Offset(size.width / 2, size.height / 2);
    final radius = size.width / 2 - 4;
    canvas.drawCircle(
      center,
      radius,
      Paint()
        ..color = const Color(0xFF2F2621)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2.5,
    );
    canvas.drawArc(
      Rect.fromCircle(center: center, radius: radius),
      angle,
      math.pi * 0.75,
      false,
      Paint()
        ..color = const Color(0xFFE5BFA0)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 3.0
        ..strokeCap = StrokeCap.round,
    );
  }

  @override
  bool shouldRepaint(covariant _OrbitalRingPainter oldDelegate) =>
      oldDelegate.angle != angle;
}
