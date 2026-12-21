import 'dart:math' as math;

// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../../l10n/app_strings.dart';
import '../../models/desktop_enums.dart';

/// Interactive 2D manual fan curve studio (`30..100 °C` × `0..100%`) with mandatory
/// `>= 85 °C -> >= 80%` / `>= 90 °C -> 100%` thermal safety floor clamping and live crosshair.
class FanCurveCanvas extends StatefulWidget {
  const FanCurveCanvas({
    super.key,
    required this.language,
    required this.points,
    this.secondaryPoints,
    this.liveTempC,
    this.liveDutyPct,
    required this.isGpuChannel,
    required this.onPointsChanged,
  });

  final Language language;
  final List<List<int>> points;
  final List<List<int>>? secondaryPoints;
  final double? liveTempC;
  final int? liveDutyPct;
  final bool isGpuChannel;
  final void Function(List<List<int>> nextPoints, {required bool commit})
      onPointsChanged;

  @override
  State<FanCurveCanvas> createState() => _FanCurveCanvasState();
}

class _FanCurveCanvasState extends State<FanCurveCanvas> {
  static const double _minTemp = 30.0;
  static const double _maxTemp = 100.0;
  static const EdgeInsets _plotPadding = EdgeInsets.fromLTRB(44, 24, 18, 30);

  int? _draggingIdx;

  static int ecDutyFromPct(int pct) =>
      ((pct.clamp(0, 100) * 229) / 100).round();

  Rect _plotRect(Size size) {
    final width = math.max(80.0, size.width - _plotPadding.horizontal);
    final height = math.max(80.0, size.height - _plotPadding.vertical);
    return Rect.fromLTWH(_plotPadding.left, _plotPadding.top, width, height);
  }

  Offset _toCanvas(Rect plot, double tempC, double dutyPct) {
    final tx = ((tempC - _minTemp) / (_maxTemp - _minTemp)).clamp(0.0, 1.0);
    final dy = (dutyPct / 100.0).clamp(0.0, 1.0);
    return Offset(
      plot.left + tx * plot.width,
      plot.bottom - dy * plot.height,
    );
  }

  ({int tempC, int dutyPct}) _fromCanvas(Rect plot, Offset pos) {
    final tx = ((pos.dx - plot.left) / plot.width).clamp(0.0, 1.0);
    final dy = ((plot.bottom - pos.dy) / plot.height).clamp(0.0, 1.0);
    return (
      tempC: (_minTemp + tx * (_maxTemp - _minTemp)).round(),
      dutyPct: (dy * 100.0).round(),
    );
  }

  int? _hitTestPoint(Rect plot, Offset pos) {
    var bestIdx = -1;
    var bestDist = 22.0;
    for (var i = 0; i < widget.points.length; i++) {
      final pt = widget.points[i];
      final center = _toCanvas(plot, pt[0].toDouble(), pt[1].toDouble());
      final dist = (center - pos).distance;
      if (dist <= bestDist) {
        bestDist = dist;
        bestIdx = i;
      }
    }
    return bestIdx >= 0 ? bestIdx : null;
  }

  List<List<int>> _updateDraggedPoint(int idx, int rawTemp, int rawDuty) {
    final pts = widget.points.map((e) => [e[0], e[1]]).toList();
    if (idx < 0 || idx >= pts.length) return pts;

    final minT = idx == 0 ? 30 : pts[idx - 1][0] + 2;
    final maxT = idx == pts.length - 1 ? 100 : pts[idx + 1][0] - 2;
    final clampedT = rawTemp.clamp(minT, math.max(minT, maxT)).toInt();

    final prevD = idx == 0 ? 0 : pts[idx - 1][1];
    final nextD = idx == pts.length - 1 ? 100 : pts[idx + 1][1];
    final safetyFloor = clampedT >= 90
        ? 100
        : clampedT >= 85
            ? 80
            : 0;
    final minD = math.max(prevD, safetyFloor);
    final maxD = math.max(minD, nextD);
    final clampedD = rawDuty.clamp(minD, maxD).toInt();

    pts[idx][0] = clampedT;
    pts[idx][1] = clampedD;

    // Ensure rightward points remain monotonic and respect thermal safety floor.
    for (var j = idx + 1; j < pts.length; j++) {
      final t = pts[j][0];
      final floorJ = t >= 90
          ? 100
          : t >= 85
              ? 80
              : 0;
      pts[j][1] = math.max(pts[j][1], math.max(pts[j - 1][1], floorJ));
    }
    return pts;
  }

  void _handleDragStart(DragStartDetails details, BoxConstraints constraints) {
    final plot = _plotRect(Size(constraints.maxWidth, constraints.maxHeight));
    final hit = _hitTestPoint(plot, details.localPosition);
    if (hit != null) {
      setState(() => _draggingIdx = hit);
    }
  }

  void _handleDragUpdate(
      DragUpdateDetails details, BoxConstraints constraints) {
    final idx = _draggingIdx;
    if (idx == null) return;
    final plot = _plotRect(Size(constraints.maxWidth, constraints.maxHeight));
    final coords = _fromCanvas(plot, details.localPosition);
    final next = _updateDraggedPoint(idx, coords.tempC, coords.dutyPct);
    widget.onPointsChanged(next, commit: false);
  }

  void _handleDragEnd() {
    if (_draggingIdx == null) return;
    setState(() => _draggingIdx = null);
    widget.onPointsChanged(
      widget.points.map((e) => [e[0], e[1]]).toList(),
      commit: true,
    );
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return LayoutBuilder(
      builder: (context, constraints) {
        return GestureDetector(
          behavior: HitTestBehavior.opaque,
          onPanStart: (d) => _handleDragStart(d, constraints),
          onPanUpdate: (d) => _handleDragUpdate(d, constraints),
          onPanEnd: (_) => _handleDragEnd(),
          onPanCancel: _handleDragEnd,
          child: CustomPaint(
            size: Size(constraints.maxWidth, constraints.maxHeight),
            painter: _FanCurvePainter(
              language: widget.language,
              scheme: scheme,
              points: widget.points,
              secondaryPoints: widget.secondaryPoints,
              liveTempC: widget.liveTempC,
              liveDutyPct: widget.liveDutyPct,
              isGpuChannel: widget.isGpuChannel,
              draggingIdx: _draggingIdx,
              plotRect: _plotRect(
                Size(constraints.maxWidth, constraints.maxHeight),
              ),
              toCanvas: _toCanvas,
              ecDutyFromPct: ecDutyFromPct,
            ),
          ),
        );
      },
    );
  }
}

class _FanCurvePainter extends CustomPainter {
  const _FanCurvePainter({
    required this.language,
    required this.scheme,
    required this.points,
    required this.secondaryPoints,
    required this.liveTempC,
    required this.liveDutyPct,
    required this.isGpuChannel,
    required this.draggingIdx,
    required this.plotRect,
    required this.toCanvas,
    required this.ecDutyFromPct,
  });

  final Language language;
  final ColorScheme scheme;
  final List<List<int>> points;
  final List<List<int>>? secondaryPoints;
  final double? liveTempC;
  final int? liveDutyPct;
  final bool isGpuChannel;
  final int? draggingIdx;
  final Rect plotRect;
  final Offset Function(Rect, double, double) toCanvas;
  final int Function(int) ecDutyFromPct;

  @override
  void paint(Canvas canvas, Size size) {
    final bgPaint = Paint()..color = scheme.surfaceContainerLowest;
    canvas.drawRRect(
      RRect.fromRectAndRadius(plotRect, const Radius.circular(8)),
      bgPaint,
    );

    // Mandatory thermal safety floor shaded region (>=85C -> >=80%, >=90C -> 100%).
    final p85_0 = toCanvas(plotRect, 85, 0);
    final p85_80 = toCanvas(plotRect, 85, 80);
    final p90_80 = toCanvas(plotRect, 90, 80);
    final p90_100 = toCanvas(plotRect, 90, 100);
    final p100_100 = toCanvas(plotRect, 100, 100);
    final p100_0 = toCanvas(plotRect, 100, 0);

    final safetyPath = Path()
      ..moveTo(p85_0.dx, p85_0.dy)
      ..lineTo(p85_80.dx, p85_80.dy)
      ..lineTo(p90_80.dx, p90_80.dy)
      ..lineTo(p90_100.dx, p90_100.dy)
      ..lineTo(p100_100.dx, p100_100.dy)
      ..lineTo(p100_0.dx, p100_0.dy)
      ..close();

    canvas.drawPath(
      safetyPath,
      Paint()..color = scheme.errorContainer.withValues(alpha: 0.36),
    );
    canvas.drawLine(
      p85_0,
      toCanvas(plotRect, 85, 100),
      Paint()
        ..color = scheme.error.withValues(alpha: 0.55)
        ..strokeWidth = 1.2,
    );

    _drawText(
      canvas,
      AppStrings.tr(language, 'EC Floor ≥ 85 °C', 'Seuil EC ≥ 85 °C'),
      Offset(p85_0.dx - 4, plotRect.top + 6),
      TextStyle(
        fontFamily: 'Roboto',
        fontSize: 10,
        fontWeight: FontWeight.w500,
        color: scheme.error,
      ),
      alignRight: true,
    );

    // Gridlines and axis labels.
    final gridPaint = Paint()
      ..color = scheme.outlineVariant.withValues(alpha: 0.65)
      ..strokeWidth = 1;
    final labelStyle = TextStyle(
      fontFamily: 'Roboto',
      fontSize: 10.5,
      color: scheme.onSurfaceVariant,
    );

    for (final d in [0, 25, 50, 75, 100]) {
      final pt = toCanvas(plotRect, 30, d.toDouble());
      canvas.drawLine(
          Offset(plotRect.left, pt.dy), Offset(plotRect.right, pt.dy), gridPaint);
      _drawText(
        canvas,
        '$d%',
        Offset(plotRect.left - 6, pt.dy - 6),
        labelStyle,
        alignRight: true,
      );
    }

    for (final t in [30, 45, 60, 75, 85, 90, 100]) {
      final pt = toCanvas(plotRect, t.toDouble(), 0);
      canvas.drawLine(
          Offset(pt.dx, plotRect.top), Offset(pt.dx, plotRect.bottom), gridPaint);
      _drawText(
        canvas,
        '$t°',
        Offset(pt.dx - 9, plotRect.bottom + 6),
        labelStyle,
      );
    }

    // Optional secondary curve when unlinked.
    if (secondaryPoints != null && secondaryPoints!.length >= 2) {
      _paintCurvePath(
        canvas,
        secondaryPoints!,
        strokeColor: scheme.tertiary.withValues(alpha: 0.55),
        fillColor: null,
        strokeWidth: 1.8,
      );
    }

    // Primary curve.
    final accentColor = isGpuChannel ? scheme.secondary : scheme.primary;
    if (points.length >= 2) {
      _paintCurvePath(
        canvas,
        points,
        strokeColor: accentColor,
        fillColor: accentColor.withValues(alpha: 0.16),
        strokeWidth: 2.6,
      );
    }

    // Live temperature crosshair & badge.
    if (liveTempC != null) {
      final clampedT = liveTempC!.clamp(30.0, 100.0);
      final duty = liveDutyPct ?? _interpolateDuty(clampedT);
      final livePt = toCanvas(plotRect, clampedT, duty.toDouble());
      final crossPaint = Paint()
        ..color = scheme.tertiary.withValues(alpha: 0.75)
        ..strokeWidth = 1.3;
      canvas.drawLine(
        Offset(livePt.dx, plotRect.top),
        Offset(livePt.dx, plotRect.bottom),
        crossPaint,
      );
      canvas.drawCircle(livePt, 5, Paint()..color = scheme.tertiary);

      final badgeText = AppStrings.tr(
        language,
        'Now: ${clampedT.round()} °C → $duty%',
        'Actuel : ${clampedT.round()} °C → $duty%',
      );
      final badgeOnRight = clampedT < 74;
      final badgePos = Offset(
        badgeOnRight ? livePt.dx + 8 : livePt.dx - 8,
        (livePt.dy - 24).clamp(plotRect.top + 4, plotRect.bottom - 24),
      );
      _drawPillBadge(
        canvas,
        badgeText,
        badgePos,
        scheme.tertiaryContainer,
        scheme.onTertiaryContainer,
        alignRight: !badgeOnRight,
      );
    }

    // Draggable control points.
    for (var i = 0; i < points.length; i++) {
      final pt = points[i];
      final center = toCanvas(plotRect, pt[0].toDouble(), pt[1].toDouble());
      final isDragging = draggingIdx == i;
      canvas.drawCircle(
        center,
        isDragging ? 8.5 : 6.5,
        Paint()..color = scheme.surface,
      );
      canvas.drawCircle(
        center,
        isDragging ? 6.5 : 5.0,
        Paint()..color = accentColor,
      );
      if (isDragging) {
        final ec = ecDutyFromPct(pt[1]);
        final tip = '${pt[0]} °C • ${pt[1]}% (EC $ec/229)';
        final onLeft = pt[0] > 78;
        _drawPillBadge(
          canvas,
          tip,
          Offset(
            onLeft ? center.dx - 10 : center.dx + 10,
            (center.dy - 28).clamp(plotRect.top + 2, plotRect.bottom - 24),
          ),
          scheme.primaryContainer,
          scheme.onPrimaryContainer,
          alignRight: onLeft,
        );
      }
    }

    // Plot border.
    canvas.drawRRect(
      RRect.fromRectAndRadius(plotRect, const Radius.circular(8)),
      Paint()
        ..color = scheme.outlineVariant
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.1,
    );
  }

  void _paintCurvePath(
    Canvas canvas,
    List<List<int>> pts, {
    required Color strokeColor,
    required Color? fillColor,
    required double strokeWidth,
  }) {
    final strokePath = Path();
    final first = toCanvas(plotRect, pts.first[0].toDouble(), pts.first[1].toDouble());
    strokePath.moveTo(plotRect.left, first.dy);
    strokePath.lineTo(first.dx, first.dy);
    for (var i = 1; i < pts.length; i++) {
      final p = toCanvas(plotRect, pts[i][0].toDouble(), pts[i][1].toDouble());
      strokePath.lineTo(p.dx, p.dy);
    }
    final last = toCanvas(plotRect, pts.last[0].toDouble(), pts.last[1].toDouble());
    strokePath.lineTo(plotRect.right, last.dy);

    if (fillColor != null) {
      final fillPath = Path.from(strokePath)
        ..lineTo(plotRect.right, plotRect.bottom)
        ..lineTo(plotRect.left, plotRect.bottom)
        ..close();
      canvas.drawPath(fillPath, Paint()..color = fillColor);
    }

    canvas.drawPath(
      strokePath,
      Paint()
        ..color = strokeColor
        ..style = PaintingStyle.stroke
        ..strokeWidth = strokeWidth
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round,
    );
  }

  int _interpolateDuty(double tempC) {
    if (points.isEmpty) return 50;
    if (tempC <= points.first[0]) return points.first[1];
    if (tempC >= points.last[0]) return points.last[1];
    for (var i = 0; i < points.length - 1; i++) {
      final p0 = points[i];
      final p1 = points[i + 1];
      if (tempC >= p0[0] && tempC <= p1[0]) {
        final span = math.max(1, p1[0] - p0[0]);
        final frac = (tempC - p0[0]) / span;
        return (p0[1] + frac * (p1[1] - p0[1])).round().clamp(0, 100);
      }
    }
    return points.last[1];
  }

  void _drawText(
    Canvas canvas,
    String text,
    Offset pos,
    TextStyle style, {
    bool alignRight = false,
  }) {
    final tp = TextPainter(
      text: TextSpan(text: text, style: style),
      textDirection: TextDirection.ltr,
    )..layout();
    final dx = alignRight ? pos.dx - tp.width : pos.dx;
    tp.paint(canvas, Offset(dx, pos.dy));
  }

  void _drawPillBadge(
    Canvas canvas,
    String text,
    Offset anchor,
    Color bg,
    Color fg, {
    bool alignRight = false,
  }) {
    final tp = TextPainter(
      text: TextSpan(
        text: text,
        style: TextStyle(
          fontFamily: 'Roboto',
          fontSize: 10.5,
          fontWeight: FontWeight.w500,
          color: fg,
        ),
      ),
      textDirection: TextDirection.ltr,
    )..layout();
    final w = tp.width + 12;
    final h = tp.height + 6;
    final left = (alignRight ? anchor.dx - w : anchor.dx)
        .clamp(plotRect.left + 4, plotRect.right - w - 4);
    final rect = Rect.fromLTWH(left, anchor.dy, w, h);
    canvas.drawRRect(
      RRect.fromRectAndRadius(rect, const Radius.circular(6)),
      Paint()..color = bg,
    );
    tp.paint(canvas, Offset(rect.left + 6, rect.top + 3));
  }

  @override
  bool shouldRepaint(covariant _FanCurvePainter oldDelegate) {
    return oldDelegate.points != points ||
        oldDelegate.secondaryPoints != secondaryPoints ||
        oldDelegate.liveTempC != liveTempC ||
        oldDelegate.liveDutyPct != liveDutyPct ||
        oldDelegate.draggingIdx != draggingIdx ||
        oldDelegate.scheme != scheme ||
        oldDelegate.language != language;
  }
}
