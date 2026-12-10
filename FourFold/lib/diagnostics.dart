import 'dart:collection';
import 'dart:convert';

/// Keeps callback errors apart from the engine's rolling output.
class DiagnosticLog {
  final _recent = _BoundedLines(256 * 1024);
  final _important = _BoundedLines(128 * 1024, headLimit: 32 * 1024);
  final Set<String> _secrets = {};
  static final _errorLine = RegExp(
    r'error|fail(?:ed|ure)?|exception|panic|win32|hresult|stderr|失败|错误|异常|权限|磁盘|空间不足',
    caseSensitive: false,
  );
  static final _secretField = RegExp(
    r'''(["']?(?:LastPasswords|password|vault|vault_passwords)["']?\s*[:=]\s*)(\[(?:[^\]"']|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')*\]|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|[^,;}\r\n]+)''',
    caseSensitive: false,
  );

  void remember(Iterable<String> values) {
    for (final value in values.where((v) => v.isNotEmpty)) {
      _secrets.add(value);
      _secrets.add(
        jsonEncode(value).substring(1, jsonEncode(value).length - 1),
      );
    }
  }

  String redact(String text) {
    var result = text.replaceAllMapped(
      _secretField,
      (m) => '${m[1]}[REDACTED]',
    );
    final secrets = _secrets.toList()
      ..sort((a, b) => b.length.compareTo(a.length));
    for (final value in secrets) {
      result = result.replaceAll(value, '[REDACTED]');
    }
    return result;
  }

  static String bounded(String text, int limit) {
    if (text.length <= limit) return text;
    final half = (limit - 80) ~/ 2;
    return '${text.substring(0, half)}\n[已截断 ${text.length - half * 2} 字符]\n${text.substring(text.length - half)}';
  }

  String record(String text, {bool important = false}) {
    final safe = redact(text);
    final recent = bounded(safe, 4096);
    _recent.add(recent);
    if (important) {
      _important.add(bounded(safe, 8192));
    } else {
      for (final line in const LineSplitter().convert(safe)) {
        if (_errorLine.hasMatch(line)) _important.add(bounded(line, 8192));
      }
    }
    return recent;
  }

  void beginRun() {
    _recent.clear();
    _important.clear();
  }

  String render(String context, Iterable<String> visibleLogs) {
    final recent = _recent.isEmpty
        ? bounded(visibleLogs.map(redact).join('\n'), 256 * 1024)
        : redact(_recent.text);
    return '${bounded(redact(context), 32 * 1024)}\n'
        '\n—— 原生回调重点与报告失败 ——\n${redact(_important.text)}\n'
        '\n—— 近期运行日志 ——\n$recent\n';
  }
}

class _BoundedLines {
  _BoundedLines(this.limit, {this.headLimit = 0});
  final int limit;
  final int headLimit;
  final _head = <String>[];
  int _headLength = 0;
  bool _headClosed = false;
  final _lines = ListQueue<String>();
  int _length = 0;
  int _omitted = 0;
  bool get isEmpty => _head.isEmpty && _lines.isEmpty;

  void add(String line) {
    if (!_headClosed && _headLength + line.length + 1 <= headLimit) {
      _head.add(line);
      _headLength += line.length + 1;
      return;
    }
    _headClosed = true;
    _lines.add(line);
    _length += line.length + 1;
    while (_length > limit - _headLength && _lines.isNotEmpty) {
      _length -= _lines.removeFirst().length + 1;
      _omitted++;
    }
  }

  void clear() {
    _head.clear();
    _headLength = 0;
    _headClosed = false;
    _lines.clear();
    _length = 0;
    _omitted = 0;
  }

  String get text =>
      '${_head.isEmpty ? '' : '${_head.join('\n')}\n'}'
      '${_omitted == 0 ? '' : '[已省略 $_omitted 条中间记录]\n'}${_lines.join('\n')}';
}
