import 'dart:convert';

import '../common.dart';
import '../consts.dart';
import 'platform_model.dart';

const kMicrophoneRedirection = 'microphone-redirection';
const kStartMicrophone = 'microphone-redirection-start';
const kStopMicrophone = 'microphone-redirection-stop';
const kAllowMicrophoneRedirection = 'allow-microphone-redirection';
const kMicrophoneInput = 'microphone-redirection-input';
const kMicrophoneInputs = 'microphone-redirection-inputs';
const kMicrophoneApps = 'microphone-redirection-apps';
const kStartMicrophoneMix = 'microphone-redirection-start-mix';
const kNativeMicrophone = 'native-microphone-driver';

Future<bool> showNativeMicrophone() async {
  try {
    return await bind.mainGetOption(key: 'native-microphone-available') == 'Y';
  } catch (_) {
    return false;
  }
}

typedef MicrophoneInput = ({String id, String name, bool isDefault});

// Only local, eligible capture endpoints. The empty ID means follow Windows
// when starting a stream, not the device that happened to be default today.
Future<List<MicrophoneInput>> microphoneInputs(SessionID sessionId) async {
  final response =
      await bind.sessionGetOption(sessionId: sessionId, arg: kMicrophoneInputs);
  final inputs = <MicrophoneInput>[];
  for (final entry in jsonDecode(response ?? '') as List) {
    if (entry
        case {'id': String id, 'name': String name, 'default': bool current}
        when id.isNotEmpty && name.isNotEmpty) {
      inputs.add((id: id, name: name, isDefault: current));
    } else {
      throw const FormatException('Invalid microphone entry');
    }
  }
  return inputs;
}

typedef AudioApplication = ({String id, String name});

Future<List<AudioApplication>> audioApplications(SessionID sessionId) async {
  final data =
      await bind.sessionGetOption(sessionId: sessionId, arg: kMicrophoneApps);
  final result = <AudioApplication>[];
  for (final value in jsonDecode(data ?? '') as List) {
    if (value case {'id': String id, 'name': String name}
        when id.startsWith('app:') && name.isNotEmpty) {
      result.add((id: id, name: name));
    } else {
      throw const FormatException('Invalid application source');
    }
  }
  return result;
}

const _labels = {
  'mix': ('Mix with another source', '混合另一個音源', '混合另一个音源'),
  'mix_start': ('Start sending mix', '開始傳送混音', '开始发送混音'),
  'mix_source': ('Additional microphone', '第二支麥克風', '第二支麦克风'),
  'mix_gain': ('Added source volume', '第二音源音量', '第二音源音量'),
  'apps': ('Apps playing audio', '正在播放音訊的應用程式', '正在播放音频的应用'),
  'apps_hint': (
    'Includes sound from the selected app and its child processes. This choice is used only until you stop.',
    '會包含所選程式和子程序的聲音。停止後不會記住第二音源。',
    '会包含所选应用及子进程的声音。停止后不会记住第二音源。'
  ),
  'no_apps': (
    'Play audio in the app, then reopen this menu.',
    '請先讓程式播放聲音，再重開選單。',
    '请先让应用播放声音，再重新打开菜单。'
  ),
  'app_error': (
    'App audio is unavailable. It requires Windows build 20348 or later.',
    '無法取得程式音訊。這項功能需要 Windows 組建 20348 以上。',
    '无法获取应用音频。此功能需要 Windows 内部版本 20348 或更高版本。'
  ),
  'driver': (
    'Use RustDesk Audio driver',
    '使用 RustDesk Audio 驅動程式',
    '使用 RustDesk Audio 驱动程序'
  ),
  'driver_hint': (
    'With this driver, choose RustDesk Microphone for one mic or RustDesk Mix Input for a mix. Changes apply the next time you start sending.',
    '使用此驅動時，單一麥克風請選 RustDesk Microphone，混音請選 RustDesk Mix Input。下次開始直通時生效。',
    '使用此驱动时，单支麦克风请选择 RustDesk Microphone，混音请选择 RustDesk Mix Input。下次启动重定向时生效。'
  ),
  'source': ('Choose a local microphone', '選擇本機麥克風', '选择本机麦克风'),
  'default': ('System default', '系統預設', '系统默认'),
  'stop_first': (
    'Stop sending audio before changing the microphone.',
    '請先停止直通，再切換麥克風。',
    '请先停止重定向，再切换麦克风。'
  ),
  'no_inputs': ('No compatible microphones found.', '找不到相容的麥克風。', '找不到兼容的麦克风。'),
  'list_failed': (
    'Could not load microphones. Reopen this menu to retry.',
    '無法取得麥克風清單，請重新開啟選單。',
    '无法获取麦克风列表，请重新打开菜单。'
  ),
  'input_unavailable': (
    'The selected microphone or app is unavailable. Choose a source again.',
    '所選的麥克風或程式無法使用，請從選單重新選擇。',
    '所选麦克风或应用不可用，请从菜单重新选择。'
  ),
  'save_failed': (
    'Could not save microphone selection.',
    '無法儲存所選的麥克風。',
    '无法保存所选的麦克风。'
  ),
  'allow': ('Allow microphone redirection', '允許麥克風直通', '允许麦克风重定向'),
  'hint': (
    'Enable audio first. One connection can send at a time. With VB-CABLE, select CABLE Output as the microphone in your app.',
    '請先啟用音訊。一次只允許一個連線傳送。使用 VB-CABLE 時，請在這台電腦的應用程式中選擇 CABLE Output 作為麥克風。',
    '请先启用音频。一次仅允许一个连接发送。使用 VB-CABLE 时，请在这台电脑的应用中选择 CABLE Output 作为麦克风。'
  ),
  'off': (
    'Send microphone to remote computer',
    '將麥克風聲音傳送到遠端電腦',
    '将麦克风声音发送到远程电脑'
  ),
  'starting': ('Starting microphone redirection', '正在啟動麥克風直通', '正在启动麦克风重定向'),
  'active': (
    'Stop sending microphone audio',
    '正在傳送麥克風，按一下停止',
    '正在发送麦克风声音，点击停止'
  ),
  'voice': (
    'End the voice call before sending microphone audio.',
    '請先結束語音通話，再傳送麥克風聲音。',
    '请先结束语音通话，再发送麦克风声音。'
  ),
  'stop_for_call': (
    'Stop microphone redirection before starting a voice call.',
    '請先停止麥克風直通，再發起語音通話。',
    '请先停止麦克风重定向，再发起语音通话。'
  ),
  'phone_permission': (
    'Allow microphone access in Android app settings to send audio.',
    '請在 Android 應用程式設定中允許使用麥克風。',
    '请在 Android 应用设置中允许使用麦克风。'
  ),
  'busy': ('Microphone redirection is busy.', '麥克風直通使用中。', '麦克风重定向正在使用中。'),
  'unavailable': (
    'Check your microphone and the virtual audio cable on the remote computer.',
    '請檢查本機麥克風及遠端電腦的虛擬音訊線。',
    '请检查本机麦克风及远程电脑的虚拟音频线。'
  ),
  'denied': (
    'Microphone redirection was denied.',
    '遠端電腦未允許麥克風直通。',
    '远程电脑未允许麦克风重定向。'
  ),
  'failed': ('Microphone redirection failed.', '麥克風直通失敗。', '麦克风重定向失败。'),
};

String microphoneText(String key) {
  final text = _labels[key] ?? _labels['failed']!;
  final saved = bind.mainGetLocalOption(key: kCommConfKeyLang);
  final lang = (saved.isEmpty ? localeName.toString() : saved).toLowerCase();
  if (!lang.startsWith('zh')) return translate(text.$1);
  final traditional = lang.contains('tw') ||
      (!lang.contains('hans') && ['hk', 'mo', 'hant'].any(lang.contains));
  return traditional ? text.$2 : text.$3;
}
