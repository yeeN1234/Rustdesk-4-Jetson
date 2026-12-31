import 'package:flutter_hbb/branding.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Nexus only replaces the default display name', () {
    expect(productName('RustDesk'), 'RustDesk Nexus');
    expect(productName('RustDesk Nexus'), 'RustDesk Nexus');
    expect(productName('RustDesk-Admin'), 'RustDesk-Admin');
    expect(productName('Support'), 'Support');
  });

  test('identify the upstream and unofficial status', () {
    expect(communityNotice('en'),
        contains('Unofficial community fork based on RustDesk 1.5.5'));
    expect(communityNotice('zh_TW'), contains('基於 RustDesk 1.5.5 的非官方社群分支'));
    expect(communityNotice('zh-Hant'), communityNotice('zh_TW'));
    expect(communityNotice('zh_CN'), contains('基于 RustDesk 1.5.5 的非官方社区分支'));
    expect(nexusProjectUrl, 'https://github.com/yeeN1234/Rustdesk-4-Jetson');
  });
}
