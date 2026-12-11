import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:fourfold/state.dart';

// Run from FourFold with FOURFOLD_NATIVE_BRIDGE_TEST=1 and set
// FOURFOLD_NATIVE_BRIDGE_ROOT to a fresh stage directory under <workspace>/.task-artifacts.
// FOURFOLD_DATA must be <root>/fixtures/native-settings-bridge and LOCALAPPDATA
// must be <root>/local-appdata. The audit reserves a separate root for every stage.
const _optIn = 'FOURFOLD_NATIVE_BRIDGE_TEST';
const _defaults = ['ikun', '爱坤', '爱坤', 'ikun', '', '', '', ''];
const _enabled = [true, true, true, true, false, false, false, false];
const _auto = [0, 0, 0, 0, 0, 0, 0, 0];
const _builtins = [
  {'Name': '爱坤', 'Password': '爱坤'},
  {'Name': 'ikun', 'Password': 'ikun'},
];

class _Fixture {
  const _Fixture(
    this.name,
    this.input, {
    this.passwords = _defaults,
    this.names = _defaults,
    this.enabled = _enabled,
    this.engines = _auto,
    this.presets = _builtins,
  });

  final String name;
  final Map<String, dynamic> input;
  final List<String> passwords;
  final List<String> names;
  final List<bool> enabled;
  final List<int> engines;
  final List<Map<String, String>> presets;
}

const _fixtures = [
  _Fixture('default Auto on all eight layers', {}),
  _Fixture(
    'explicit blank builtin',
    {
      'Entries': [
        {'Name': 'ikun', 'Password': ''},
      ],
    },
    passwords: ['', '爱坤', '爱坤', '', '', '', '', ''],
    presets: [
      {'Name': 'ikun', 'Password': ''},
      {'Name': '爱坤', 'Password': '爱坤'},
    ],
  ),
  _Fixture(
    'null builtin and null lists',
    {
      'Entries': [
        {'Name': 'ikun', 'Password': null},
      ],
      'LastPasswords': null,
      'LastPresetNames': null,
      'LayerEnabled': null,
      'LayerEngines': null,
    },
    presets: [
      {'Name': 'ikun', 'Password': 'ikun'},
      {'Name': '爱坤', 'Password': '爱坤'},
    ],
  ),
  _Fixture(
    'audited null slots, custom builtin and engine bounds',
    {
      'Entries': [
        {'Name': 'custom', 'Password': 'fixture-custom'},
        {'Name': 'ikun', 'Password': 'fixture-builtin-override'},
      ],
      'LastPasswords': ['', null, 'fixture-layer', null, 'later-secret'],
      'LastPresetNames': ['', 'custom', '', 'ikun'],
      'LayerEnabled': [false, null, true, null, true, false],
      'LayerEngines': [3, null, 2, 99, -1],
    },
    passwords: [
      '',
      'fixture-custom',
      'fixture-layer',
      'fixture-builtin-override',
      'later-secret',
      '',
      '',
      '',
    ],
    names: ['', 'custom', '', 'ikun', '', '', '', ''],
    enabled: [false, true, true, true, true, false, false, false],
    engines: [3, 0, 2, 3, 0, 0, 0, 0],
    presets: [
      {'Name': 'custom', 'Password': 'fixture-custom'},
      {'Name': 'ikun', 'Password': 'fixture-builtin-override'},
      {'Name': '爱坤', 'Password': '爱坤'},
    ],
  ),
  _Fixture(
    'explicit choices on layers five through eight',
    {
      'Entries': [
        {'Name': 'custom', 'Password': 'fixture-extra'},
      ],
      'LastPasswords': [
        null,
        null,
        null,
        null,
        'fixture-five',
        '',
        null,
        'fixture-eight',
      ],
      'LastPresetNames': [
        null,
        null,
        null,
        null,
        'custom',
        'ikun',
        '爱坤',
        'custom',
      ],
      'LayerEnabled': [null, false, null, true, true, false, true, true],
      'LayerEngines': [null, 1, 2, 3, 1, 2, 3, 0],
      'UseRamDisk': true,
      'RamDiskSizeMb': 8192,
      'Parallelism': 3,
      'FolderPerArchive': false,
      'DeleteOuter': true,
    },
    passwords: [
      'ikun',
      '爱坤',
      '爱坤',
      'ikun',
      'fixture-five',
      '',
      '爱坤',
      'fixture-eight',
    ],
    names: ['ikun', '爱坤', '爱坤', 'ikun', 'custom', 'ikun', '爱坤', 'custom'],
    enabled: [true, false, true, true, true, false, true, true],
    engines: [0, 1, 2, 3, 1, 2, 3, 0],
    presets: [
      {'Name': 'custom', 'Password': 'fixture-extra'},
      {'Name': '爱坤', 'Password': '爱坤'},
      {'Name': 'ikun', 'Password': 'ikun'},
    ],
  ),
  _Fixture(
    'orphan with blank Name is discarded before password fallback',
    {
      'Entries': [
        {'Name': '', 'Password': 'fixture-orphan'},
      ],
      'LastPresetNames': [''],
    },
    names: ['', '爱坤', '爱坤', 'ikun', '', '', '', ''],
  ),
  _Fixture('orphan with missing Name is discarded before password fallback', {
    'Entries': [
      {'Password': 'fixture-orphan'},
    ],
  }),
];

String _normalized(String path) => Directory(path).absolute.path
    .replaceAll('\\', '/')
    .replaceFirst(RegExp(r'/+$'), '')
    .toLowerCase();

void _expectSettings(Map<String, dynamic> settings, _Fixture fixture) {
  expect(settings['LastPasswords'], fixture.passwords);
  expect(settings['LastPresetNames'], fixture.names);
  expect(settings['LayerEnabled'], fixture.enabled);
  expect(settings['LayerEngines'], fixture.engines);
  expect(settings['Entries'], fixture.presets);
}

void _expectState(AppState state, _Fixture fixture) {
  expect(state.core, isNotNull);
  expect(state.version, '2.4.5');
  expect(state.layers, hasLength(8));
  expect(state.layers.map((layer) => layer.password), fixture.passwords);
  expect(state.layers.map((layer) => layer.enabled), fixture.enabled);
  expect(state.layers.map((layer) => layer.engine), fixture.engines);
  expect(state.presets, fixture.presets);
  _expectSettings(state.buildSettings(), fixture);
  expect(state.automaticOutput, isTrue);
  expect(state.temp, isEmpty);
  expect(state.deleteOuter, fixture.input['DeleteOuter'] ?? false);
  expect(state.useRam, fixture.input['UseRamDisk'] ?? false);
  expect(state.ramMb, fixture.input['RamDiskSizeMb'] ?? 4096);
  expect(state.parallel, fixture.input['Parallelism'] ?? 2);
  expect(state.folderPerArchive, fixture.input['FolderPerArchive'] ?? true);
}

void main() {
  final optedIn = Platform.environment[_optIn] == '1';
  group('production native vault -> fl_init -> AppState', () {
    late Directory dataDirectory;
    late File settingsFile;

    setUpAll(() {
      expect(
        Platform.isWindows,
        isTrue,
        reason: 'Uses the Windows release DLL',
      );
      final workspace = Directory.current.parent.resolveSymbolicLinksSync();
      final configuredRoot =
          Platform.environment['FOURFOLD_NATIVE_BRIDGE_ROOT'];
      expect(
        configuredRoot,
        isNotNull,
        reason: 'Set FOURFOLD_NATIVE_BRIDGE_ROOT explicitly',
      );
      expect(configuredRoot, isNotEmpty);
      final artifacts = Directory(configuredRoot!);
      expect(artifacts.isAbsolute, isTrue);
      expect(
        _normalized(artifacts.path),
        startsWith('${_normalized('$workspace/.task-artifacts')}/'),
        reason: 'The bridge root must stay inside workspace .task-artifacts',
      );
      expect(
        artifacts.existsSync(),
        isTrue,
        reason: 'Reserve a fresh stage root',
      );
      expect(
        _normalized(artifacts.resolveSymbolicLinksSync()),
        _normalized(artifacts.path),
        reason: 'The bridge root must not redirect outside its stage',
      );
      final expectedData = Directory(
        '${artifacts.path}/fixtures/native-settings-bridge',
      );
      final expectedLocal = Directory('${artifacts.path}/local-appdata');
      final configuredData = Platform.environment['FOURFOLD_DATA'];
      final configuredLocal = Platform.environment['LOCALAPPDATA'];
      expect(configuredData, isNotNull, reason: 'Set FOURFOLD_DATA explicitly');
      expect(configuredData, isNotEmpty);
      expect(
        _normalized(configuredData!),
        _normalized(expectedData.path),
        reason: 'FOURFOLD_DATA must name the dedicated workspace fixture',
      );
      expect(
        configuredLocal,
        isNotNull,
        reason: 'Isolate the native vault fallback with LOCALAPPDATA',
      );
      expect(_normalized(configuredLocal!), _normalized(expectedLocal.path));
      expectedData.createSync(recursive: true);
      expectedLocal.createSync(recursive: true);
      for (final directory in [expectedData, expectedLocal]) {
        expect(
          _normalized(directory.resolveSymbolicLinksSync()),
          _normalized(directory.path),
          reason: 'Fixture directories must stay inside the workspace',
        );
      }
      dataDirectory = expectedData;
      settingsFile = File('${dataDirectory.path}/passwords.json');
    });

    setUp(() {
      expect(
        FileSystemEntity.typeSync(settingsFile.path, followLinks: false),
        isNot(FileSystemEntityType.link),
        reason: 'The synthetic vault must be a regular fixture file',
      );
    });

    AppState openState() {
      final state = AppState();
      addTearDown(state.dispose);
      expect(state.version, '2.4.5');
      state.init();
      expect(_normalized(state.configDir), _normalized(dataDirectory.path));
      return state;
    }

    for (final fixture in _fixtures) {
      test('${fixture.name}: JSON and two persistent reloads', () {
        final original = jsonEncode(fixture.input);
        settingsFile.writeAsStringSync(original, flush: true);
        final state = openState();
        expect(_normalized(state.settingsPath), _normalized(settingsFile.path));
        _expectState(state, fixture);
        expect(AppState.engineLabels, {
          0: '自动',
          1: 'PEA',
          2: '7-Zip',
          3: 'Paranoia',
        });
        final native = state.core!.init(dataDirectory.path);
        expect(native, isNot(contains('error')));
        expect(
          _normalized(native['path'] as String),
          _normalized(settingsFile.path),
        );
        expect(native['presets'], fixture.presets);
        _expectSettings(
          (native['settings'] as Map).cast<String, dynamic>(),
          fixture,
        );
        expect(
          settingsFile.readAsStringSync(),
          original,
          reason: 'Initialization must not rewrite the input fixture',
        );
        final expected = jsonDecode(jsonEncode(state.buildSettings()));
        state.persist();
        expect(state.logs.join('\n'), isNot(contains('失败')));
        final firstSaved = settingsFile.readAsBytesSync();
        _expectSettings(
          (jsonDecode(utf8.decode(firstSaved)) as Map).cast<String, dynamic>(),
          fixture,
        );
        for (var cycle = 0; cycle < 2; cycle++) {
          final restored = openState();
          _expectState(restored, fixture);
          expect(restored.buildSettings(), expected);
          restored.persist();
          expect(restored.logs.join('\n'), isNot(contains('失败')));
          expect(
            settingsFile.readAsBytesSync(),
            firstSaved,
            reason: 'Reload/save cycle $cycle must remain byte stable',
          );
        }
      });
    }

    for (final malformed in <String, String>{
      '{"Entries":[': 'JSON',
      '{"LastPasswords":"fixture-wrong-type"}': 'LastPasswords',
    }.entries) {
      test(
        'malformed ${malformed.value}: clears stale state and preserves bytes',
        () {
          settingsFile.writeAsStringSync(jsonEncode(_fixtures[3].input));
          final state = openState();
          _expectState(state, _fixtures[3]);
          settingsFile.writeAsStringSync(malformed.key, flush: true);
          final corruptBytes = settingsFile.readAsBytesSync();
          state.init();
          expect(state.settingsPath, isEmpty);
          expect(state.layers.map((layer) => layer.password), _defaults);
          expect(state.layers.map((layer) => layer.enabled), _enabled);
          expect(state.layers.map((layer) => layer.engine), _auto);
          expect(state.buildSettings()['LastPresetNames'], _defaults);
          expect(state.presets, _builtins);
          expect(
            state.presets.any((preset) => preset['Name'] == 'custom'),
            isFalse,
          );
          final loadError = state.logs.lastWhere(
            (line) => line.contains('读取设置失败'),
          );
          expect(loadError, contains(malformed.value));
          expect(loadError, contains('原文件已保留'));
          final native = state.core!.init(dataDirectory.path);
          expect(native.keys, ['error']);
          expect(native['error'], contains(malformed.value));
          state.persist();
          expect(state.logs.join('\n'), contains('保存设置失败'));
          expect(settingsFile.readAsBytesSync(), corruptBytes);
          state.setLayerEngine(7, 1);
          expect(settingsFile.readAsBytesSync(), corruptBytes);
          state.log('bridge regression later activity');
          expect(state.logs, contains(loadError));
          expect(state.buildDiagnosticReport(), contains(malformed.value));
          expect(state.buildDiagnosticReport(), contains('保存设置失败'));
        },
      );
    }

    test(
      'corruption after a successful init blocks saving and remains visible',
      () {
        settingsFile.writeAsStringSync(jsonEncode(_fixtures[3].input));
        final state = openState();
        _expectState(state, _fixtures[3]);
        settingsFile.writeAsStringSync('{"Entries":[', flush: true);
        final corruptBytes = settingsFile.readAsBytesSync();
        state.setParallel(3);
        final saveError = state.logs.lastWhere(
          (line) => line.contains('保存设置失败'),
        );
        expect(saveError, contains('原文件已保留'));
        expect(settingsFile.readAsBytesSync(), corruptBytes);
        state.init();
        expect(state.layers.map((layer) => layer.password), _defaults);
        expect(state.presets, _builtins);
        expect(state.logs, contains(saveError));
        expect(state.logs.join('\n'), contains('读取设置失败'));
        state.persist();
        expect(settingsFile.readAsBytesSync(), corruptBytes);
      },
    );
  }, skip: optedIn ? false : 'Opt in with $_optIn=1 and isolated fixture paths');
}
