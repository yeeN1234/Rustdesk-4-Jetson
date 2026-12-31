// UI only. Installation, printer, storage and URI code still use the app ID.
const nexusProjectUrl = 'https://github.com/yeeN1234/Rustdesk-4-Jetson';

String productName(String identity) =>
    identity == 'RustDesk' ? 'RustDesk Nexus' : identity;

String communityNotice(String locale) {
  final language = locale.toLowerCase();
  if (!language.startsWith('zh')) {
    return 'Unofficial community fork based on RustDesk 1.5.5.';
  }
  final traditional = language.contains('tw') ||
      (!language.contains('hans') &&
          ['hk', 'mo', 'hant'].any(language.contains));
  return traditional
      ? '基於 RustDesk 1.5.5 的非官方社群分支。'
      : '基于 RustDesk 1.5.5 的非官方社区分支。';
}
