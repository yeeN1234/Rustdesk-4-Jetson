import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/generated_bridge.dart';
import 'package:flutter_hbb/mobile/widgets/microphone_button.dart';
import 'package:flutter_hbb/models/chat_model.dart';
import 'package:flutter_hbb/models/input_model.dart';
import 'package:flutter_hbb/models/microphone_redirection.dart';
import 'package:flutter_hbb/models/model.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:get/get.dart';
import 'package:provider/provider.dart';
import 'package:uuid/uuid.dart';

class _Binding extends Fake implements RustdeskImpl {
  final calls = <String>[];

  @override
  Future<void> sessionSetCommon(
      {required UuidValue sessionId,
      required String key,
      required String value,
      dynamic hint}) async {
    expect(value, isEmpty);
    calls.add(key);
  }

  @override
  String mainGetLocalOption({required String key, dynamic hint}) => 'en';

  @override
  String translate(
          {required String name, required String locale, dynamic hint}) =>
      name;
}

class _Input extends Fake implements InputModel {
  @override
  void refreshMousePos() {}
}

class _Chat extends Fake implements ChatModel {
  @override
  final voiceCallStatus = Rx(VoiceCallStatus.notStarted);
}

class _Session extends Fake implements FFI {
  @override
  final UuidValue sessionId = Uuid().v4obj();
  @override
  final inputModel = _Input();
  @override
  final chatModel = _Chat();
  @override
  late final ffiModel = FfiModel(WeakReference(this));
  int requests = 0;
  late final grant = Completer<bool>();

  @override
  Future<bool> invokeMethod(String method, [dynamic arguments]) {
    expect(method, 'request_microphone_permission');
    requests++;
    return grant.future;
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late _Binding binding;
  late _Session session;
  late FfiModel model;

  setUp(() {
    binding = _Binding();
    platformFFI.setBindingForTesting(binding);
    session = _Session();
    model = session.ffiModel;
    model.pi.features.microphoneRedirection = true;
    model.waitForFirstImage.value = false;
  });

  Future<void> show(WidgetTester tester) async {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpWidget(ChangeNotifierProvider<FfiModel>.value(
      value: model,
      child: MaterialApp(
        home: Scaffold(body: MobileMicrophoneButton(ffi: session)),
      ),
    ));
  }

  Future<void> receive(String state) =>
      model.startEventListener(session.sessionId, '')({
        'name': 'microphone_redirection',
        'state': state,
      });

  testWidgets('Unsupported peers never prompt for microphone permission',
      (tester) async {
    model.pi.features.microphoneRedirection = false;
    await show(tester);
    expect(find.byType(IconButton), findsNothing);
    expect(session.requests, 0);
  });

  testWidgets('Audio denial and voice calls prevent a new capture',
      (tester) async {
    model.setPermissions({'audio': false});
    await show(tester);
    await tester.tap(find.byType(IconButton));
    model.setPermissions({'audio': true});
    session.chatModel.voiceCallStatus.value = VoiceCallStatus.connected;
    await tester.pump();
    await tester.tap(find.byType(IconButton));
    expect(session.requests, 0);
    expect(binding.calls, isEmpty);
  });

  testWidgets('Phone permission denial sends nothing and permits retry',
      (tester) async {
    await show(tester);
    await tester.tap(find.byType(IconButton));
    session.grant.complete(false);
    await tester.pumpAndSettle();
    expect(binding.calls, isEmpty);
    expect(tester.widget<IconButton>(find.byType(IconButton)).onPressed,
        isNotNull);
  });

  testWidgets(
      'Permission waits for focus, only explicit tap starts, and stop '
      'works while negotiating and after authorization changes',
      (tester) async {
    await show(tester);
    expect(session.requests, 0);
    await tester.tap(find.byType(IconButton));
    await tester.tap(find.byType(IconButton));
    expect(session.requests, 1);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    session.grant.complete(true);
    await tester.pump();
    expect(binding.calls, isEmpty);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    expect(binding.calls, [kStartMicrophone]);
    await receive('starting');
    await tester.pump();
    await tester.tap(find.byIcon(Icons.hourglass_top));
    expect(binding.calls.last, kStopMicrophone);
    model.setPermissions({'audio': false});
    await receive('active');
    await tester.pump();
    await tester.tap(find.byIcon(Icons.mic));
    expect(binding.calls, [kStartMicrophone, kStopMicrophone, kStopMicrophone]);
    await receive('off');
    await tester.pump();
    expect(find.byIcon(Icons.mic_off), findsOneWidget);
  });

  testWidgets('Late grant cannot start capture after disconnect',
      (tester) async {
    await show(tester);
    await tester.tap(find.byType(IconButton));
    await tester.pumpWidget(const SizedBox.shrink());
    session.grant.complete(true);
    await tester.pump();
    expect(binding.calls, isEmpty);
  });

  testWidgets('Background grant cannot arm capture on the next resume',
      (tester) async {
    await show(tester);
    await tester.tap(find.byType(IconButton));
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    session.grant.complete(true);
    await tester.pump();
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    expect(binding.calls, isEmpty);
    expect(session.requests, 1);
  });

  testWidgets('Peer revocation during the phone prompt prevents capture',
      (tester) async {
    await show(tester);
    await tester.tap(find.byType(IconButton));
    model.setPermissions({'audio': false});
    session.grant.complete(true);
    await tester.pumpAndSettle();
    expect(binding.calls, isEmpty);
    expect(session.requests, 1);
  });
}
