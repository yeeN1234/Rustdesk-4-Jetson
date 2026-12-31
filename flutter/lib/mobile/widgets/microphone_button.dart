import 'dart:async';

import 'package:flutter/material.dart';
import 'package:get/get.dart';
import 'package:provider/provider.dart';

import '../../common.dart';
import '../../models/chat_model.dart';
import '../../models/microphone_redirection.dart';
import '../../models/model.dart';
import '../../models/platform_model.dart';

// Stop, including while negotiating, must never toggle a stopped session back on.
Future<void> stopMobileMicrophone(FFI ffi) async {
  try {
    await bind.sessionSetCommon(
        sessionId: ffi.sessionId, key: kStopMicrophone, value: '');
  } catch (_) {
    // The session can already have been removed by the disconnect handler.
    if (ffi.ffiModel.sendingMicrophone) showToast(microphoneText('failed'));
  }
}

class MobileMicrophoneButton extends StatefulWidget {
  const MobileMicrophoneButton({super.key, required this.ffi});

  final FFI ffi;

  @override
  State<MobileMicrophoneButton> createState() => _MobileMicrophoneButtonState();
}

class _MobileMicrophoneButtonState extends State<MobileMicrophoneButton> {
  bool _requesting = false;

  String? _blocked(FfiModel model) {
    if (widget.ffi.chatModel.voiceCallStatus.value !=
        VoiceCallStatus.notStarted) {
      return 'voice';
    }
    return model.permissions['audio'] == false ? 'denied' : null;
  }

  Future<void> _start() async {
    if (_requesting) return;
    final ffi = widget.ffi;
    final id = ffi.sessionId;
    final model = ffi.ffiModel;
    if (model.sendingMicrophone || _blocked(model) != null) return;
    setState(() => _requesting = true);
    try {
      final allowed = await ffi.invokeMethod('request_microphone_permission');
      if (!mounted) return;
      if (!allowed) {
        showToast(microphoneText('phone_permission'));
        return;
      }
      // The Android permission result can arrive before the dialog gives
      // focus back to Flutter. Don't arm the next app launch or another peer.
      final binding = WidgetsBinding.instance;
      if (binding.lifecycleState == AppLifecycleState.inactive) {
        final focus = Completer<void>();
        final listener = AppLifecycleListener(onStateChange: (_) {
          if (!focus.isCompleted) focus.complete();
        });
        try {
          await focus.future
              .timeout(const Duration(seconds: 2), onTimeout: () {});
        } finally {
          listener.dispose();
        }
      }
      if (!mounted ||
          id != ffi.sessionId ||
          binding.lifecycleState != AppLifecycleState.resumed ||
          ModalRoute.of(context)?.isCurrent != true ||
          !model.pi.features.microphoneRedirection ||
          model.waitForFirstImage.value ||
          model.sendingMicrophone ||
          _blocked(model) != null) return;
      await bind.sessionSetCommon(
          sessionId: id, key: kStartMicrophone, value: '');
    } catch (_) {
      if (mounted) showToast(microphoneText('failed'));
    } finally {
      if (mounted) setState(() => _requesting = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final model = context.watch<FfiModel>();
    if (!model.pi.features.microphoneRedirection) {
      return const SizedBox.shrink();
    }
    return Obx(() {
      final blocked = _blocked(model);
      final sending = model.sendingMicrophone;
      final disabled = !sending &&
          (_requesting || blocked != null || model.waitForFirstImage.value);
      final state = sending
          ? model.microphoneState
          : _requesting
              ? 'starting'
              : blocked ?? model.microphoneState;
      final (icon, color) = switch (state) {
        'active' => (Icons.mic, Colors.red.shade700),
        'starting' => (Icons.hourglass_top, Colors.blue.shade800),
        'off' || 'voice' || 'denied' => (Icons.mic_off, Colors.transparent),
        _ => (Icons.error_outline, Colors.deepOrange.shade800),
      };
      return Semantics(
        toggled: sending,
        child: IconButton(
          tooltip: microphoneText(state),
          iconSize: 32,
          color: Colors.white,
          disabledColor: Colors.white54,
          icon: DecoratedBox(
            decoration: BoxDecoration(shape: BoxShape.circle, color: color),
            child: Padding(
              padding: const EdgeInsets.all(4),
              child: Icon(icon, size: 24),
            ),
          ),
          onPressed: disabled
              ? null
              : sending
                  ? () => stopMobileMicrophone(widget.ffi)
                  : _start,
        ),
      );
    });
  }
}
