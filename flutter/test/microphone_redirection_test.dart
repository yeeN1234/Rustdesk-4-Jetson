import 'dart:convert';
import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart'
    show ColorThemeExtension, mainGetBoolOptionSync;
import 'package:flutter_hbb/consts.dart' show kCommConfKeyLang;
import 'package:flutter_hbb/desktop/widgets/remote_toolbar.dart'
    show MicrophoneInputMenu;
import 'package:flutter_hbb/generated_bridge.dart';
import 'package:flutter_hbb/models/input_model.dart';
import 'package:flutter_hbb/models/microphone_redirection.dart';
import 'package:flutter_hbb/models/model.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:provider/provider.dart';
import 'package:uuid/uuid.dart';

class _Binding extends Fake implements RustdeskImpl {
  String language = 'en';
  String permission = '';
  String? inputs = '''[
    {"id":"one","name":"Built-in","default":true},
    {"id":"two","name":"USB headset","default":false}
  ]''';
  int enumerations = 0;
  int appQueries = 0;
  String? apps = '[{"id":"app:test","name":"Presentation.exe"}]';
  final starts = <Map<String, dynamic>>[];
  String selected = '';
  final writes = <String>[];

  @override
  Future<String?> sessionGetOption(
      {required UuidValue sessionId, required String arg, dynamic hint}) async {
    if (arg == kMicrophoneApps) {
      appQueries++;
      return apps;
    }
    expect(arg, 'microphone-redirection-inputs');
    enumerations++;
    return inputs;
  }

  @override
  Future<void> sessionSetCommon(
      {required UuidValue sessionId,
      required String key,
      required String value,
      dynamic hint}) async {
    expect(key, kStartMicrophoneMix);
    starts.add(jsonDecode(value) as Map<String, dynamic>);
  }

  @override
  String getLocalFlutterOption({required String k, dynamic hint}) {
    expect(k, 'microphone-redirection-input');
    return selected;
  }

  @override
  Future<void> setLocalFlutterOption(
      {required String k, required String v, dynamic hint}) async {
    expect(k, 'microphone-redirection-input');
    writes.add(v);
    selected = v;
  }

  @override
  String mainGetLocalOption({required String key, dynamic hint}) {
    expect(key, kCommConfKeyLang);
    return language;
  }

  @override
  String mainGetOptionSync({required String key, dynamic hint}) {
    expect(key, 'allow-microphone-redirection');
    return permission;
  }

  @override
  String translate(
          {required String name, required String locale, dynamic hint}) =>
      name;
}

class _Input extends Fake implements InputModel {
  @override
  void refreshMousePos() {}
}

class _Session extends Fake implements FFI {
  @override
  final UuidValue sessionId = Uuid().v4obj();
  @override
  final inputModel = _Input();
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
    model = FfiModel(WeakReference(session));
  });

  Future<void> receive(String state, {String input = ''}) =>
      model.startEventListener(session.sessionId, '')({
        'name': 'microphone_redirection',
        'state': state,
        'input': input,
      });

  Widget menu({bool horizontal = true}) =>
      ChangeNotifierProvider<FfiModel>.value(
        value: model,
        child: MaterialApp(
          theme: ThemeData(extensions: [ColorThemeExtension.light]),
          home: Scaffold(
            body: Center(
              child: MicrophoneInputMenu(ffi: session, horizontal: horizontal),
            ),
          ),
        ),
      );

  Future<void> open(WidgetTester tester) async {
    await tester.tap(find.byIcon(Icons.arrow_drop_down));
    await tester.pumpAndSettle();
  }

  Future<void> openMix(WidgetTester tester) async {
    await open(tester);
    await tester.tap(find.text(microphoneText('mix')));
    await tester.pumpAndSettle();
  }

  testWidgets('Only an explicit start sends the selected application mix',
      (tester) async {
    model.pi.features.microphoneRedirection = true;
    await tester.pumpWidget(menu());
    expect(binding.appQueries, 0);
    await openMix(tester);
    expect(binding.appQueries, 1);
    expect(binding.starts, isEmpty);
    await tester.tap(find.text('Presentation.exe'));
    await tester.pumpAndSettle();
    expect(binding.starts, isEmpty);
    await tester.tap(find.text(microphoneText('mix_start')));
    await tester.pumpAndSettle();
    expect(binding.starts, [
      {'primary': 'one', 'source': 'app:test', 'percent': 50}
    ]);
    expect(binding.writes, isEmpty);
    await openMix(tester);
    expect(binding.appQueries, 2);
    expect(
        tester
            .widgetList<RadioMenuButton<String>>(
                find.byType(RadioMenuButton<String>))
            .where((b) => b.value == 'app:test')
            .single
            .groupValue,
        isNull);
  });

  testWidgets('Second mic works without an app and cannot equal the first',
      (tester) async {
    binding.selected = 'two';
    binding.apps = '[]';
    model.pi.features.microphoneRedirection = true;
    await tester.pumpWidget(menu());
    await openMix(tester);
    expect(find.text(microphoneText('no_apps')), findsOneWidget);
    expect(find.text('USB headset'),
        findsNWidgets(2)); // primary label and saved choice
    await tester.tap(find.text('Built-in').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text(microphoneText('mix_start')));
    await tester.pumpAndSettle();
    expect(binding.starts, [
      {'primary': 'two', 'source': 'one', 'percent': 50}
    ]);
    expect(binding.selected, 'two');
  });

  testWidgets(
      'Volume belongs to this mix, and a failed app query still allows a second mic',
      (tester) async {
    model.pi.features.microphoneRedirection = true;
    binding.apps = null;
    await tester.pumpWidget(menu());
    await openMix(tester);
    expect(find.text(microphoneText('app_error')), findsOneWidget);
    await tester.tap(find.text('USB headset').last);
    await tester.pumpAndSettle();
    final slider = find.byType(Slider);
    await tester.drag(slider, const Offset(55, 0));
    await tester.pumpAndSettle();
    final volume = tester.widget<Slider>(slider).value.round();
    expect(volume, greaterThan(50));
    expect(binding.starts, isEmpty);
    await tester.tap(find.text(microphoneText('mix_start')));
    await tester.pumpAndSettle();
    expect(binding.starts.single['percent'], volume);
    await openMix(tester);
    expect(tester.widget<Slider>(slider).value, 50);
  });

  testWidgets('No access to application sources after permission denial',
      (tester) async {
    model.pi.features.microphoneRedirection = true;
    model.permissions['audio'] = false;
    await tester.pumpWidget(menu());
    await open(tester);
    expect(find.text(microphoneText('mix')), findsNothing);
    expect(binding.appQueries, 0);
    expect(binding.starts, isEmpty);
  });

  testWidgets(
      'A saved microphone that disappeared cannot be mixed with another input',
      (tester) async {
    binding.selected = 'missing';
    model.pi.features.microphoneRedirection = true;
    await tester.pumpWidget(menu());
    await open(tester);
    expect(find.text(microphoneText('input_unavailable')), findsOneWidget);
    expect(find.text(microphoneText('mix')), findsNothing);
    expect(binding.appQueries, 0);
    expect(binding.starts, isEmpty);
  });

  testWidgets(
      'A long application name and a long microphone name fit in the mix selector',
      (tester) async {
    model.pi.features.microphoneRedirection = true;
    binding.language = 'zh-TW';
    final long = List.filled(12, '音訊輸入裝置').join();
    binding.inputs = jsonEncode([
      {'id': 'one', 'name': long, 'default': true},
    ]);
    binding.apps = jsonEncode([
      {'id': 'app:test', 'name': '$long.exe'}
    ]);
    await tester.pumpWidget(menu());
    await openMix(tester);
    expect(find.text('$long.exe'), findsOneWidget);
    expect(tester.takeException(), isNull);
    expect(binding.starts, isEmpty);
  });

  testWidgets('Local mic choice is explicit and refreshes when reopened',
      (tester) async {
    await tester.pumpWidget(menu());
    expect(find.byIcon(Icons.arrow_drop_down), findsNothing);
    model.pi.features.microphoneRedirection = true;
    await receive('off');
    await tester.pump();
    expect(binding.enumerations, 0);
    await open(tester);
    expect(find.text('System default — Built-in'), findsOneWidget);
    expect(binding.enumerations, 1);
    await tester.tap(find.text('USB headset'));
    await tester.pumpAndSettle();
    expect(binding.writes, ['two']);
    expect(model.sendingMicrophone, isFalse);

    binding.inputs = '[{"id":"one","name":"Built-in","default":true}]';
    await open(tester);
    expect(binding.enumerations, 2);
    expect(find.text(microphoneText('input_unavailable')), findsOneWidget);
    expect(binding.writes, ['two']);
    await tester.tap(find.text('System default — Built-in'));
    await tester.pumpAndSettle();
    expect(binding.writes, ['two', '']);
  });

  testWidgets('Active stream reports the actual source and locks selection',
      (tester) async {
    model.pi.features.microphoneRedirection = true;
    await receive('starting');
    await tester.pumpWidget(menu(horizontal: false));
    await open(tester);
    expect(find.text(microphoneText('stop_first')), findsOneWidget);
    await receive('active', input: 'USB headset');
    await tester.pumpAndSettle();
    expect(find.text('USB headset'), findsOneWidget);
    expect(binding.enumerations, 0);
    expect(binding.writes, isEmpty);
    await receive('off');
    await tester.pumpAndSettle();
    expect(model.microphoneActiveInput, isEmpty);
  });

  testWidgets('Empty and failed lists do not overwrite a saved choice',
      (tester) async {
    model.pi.features.microphoneRedirection = true;
    binding.selected = 'two';
    binding.inputs = '[]';
    await tester.pumpWidget(menu());
    await open(tester);
    expect(find.text(microphoneText('no_inputs')), findsOneWidget);
    await tester.tapAt(const Offset(8, 8));
    await tester.pumpAndSettle();
    binding.inputs = null;
    await open(tester);
    expect(find.text(microphoneText('list_failed')), findsOneWidget);
    expect(binding.writes, isEmpty);
  });

  test('Microphone redirection requires explicit permission', () {
    for (final value in ['', 'N', 'Y']) {
      binding.permission = value;
      expect(mainGetBoolOptionSync(kAllowMicrophoneRedirection), value == 'Y');
    }
  });

  test('A peer without the feature cannot start redirection', () async {
    expect(model.pi.features.microphoneRedirection, isFalse);
    await receive('active', input: 'Unavailable');
    expect(model.microphoneState, 'off');
    expect(model.microphoneActiveInput, isEmpty);
    expect(model.sendingMicrophone, isFalse);
  });

  test('Starting and active both reserve the microphone until stopped',
      () async {
    model.pi.features.microphoneRedirection = true;
    final changes = <String>[];
    model.addListener(() => changes.add(model.microphoneState));
    await receive('starting');
    expect(model.sendingMicrophone, isTrue);
    await receive('active');
    expect(model.sendingMicrophone, isTrue);
    await receive('off');
    expect(model.sendingMicrophone, isFalse);
    expect(changes, ['starting', 'active', 'off']);
  });

  test('A rejected or failed request clears the pending state', () async {
    model.pi.features.microphoneRedirection = true;
    for (final failure in [
      'denied',
      'busy',
      'unavailable',
      'input_unavailable',
      'failed'
    ]) {
      await receive('starting');
      await receive(failure);
      expect(model.microphoneState, failure);
      expect(model.sendingMicrophone, isFalse);
    }
  });

  test('Clearing the session drops the feature and ignores late updates',
      () async {
    model.pi.features.microphoneRedirection = true;
    await receive('active', input: 'USB headset');
    expect(model.microphoneActiveInput, 'USB headset');
    model.clear();
    expect(model.microphoneActiveInput, isEmpty);
    expect(model.pi.features.microphoneRedirection, isFalse);
    await receive('active');
    expect(model.microphoneState, 'off');
    expect(model.sendingMicrophone, isFalse);
  });

  test('Microphone labels follow changes to the selected language', () {
    expect(microphoneText('allow'), 'Allow microphone redirection');
    for (final lang in ['zh-TW', 'zh_HK', 'zh-MO', 'zh-Hant']) {
      binding.language = lang;
      expect(microphoneText('allow'), '允許麥克風直通');
    }
    for (final lang in ['zh-CN', 'zh-Hans', 'zh']) {
      binding.language = lang;
      expect(microphoneText('allow'), '允许麦克风重定向');
    }
  });
}
