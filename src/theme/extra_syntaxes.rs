use syntect::parsing::{SyntaxDefinition, SyntaxSet, SyntaxSetBuilder};

/// Build the full SyntaxSet: syntect's ~50 built-in grammars + 14 modern developer grammars.
pub fn build_extended_syntax_set() -> SyntaxSet {
    let mut builder: SyntaxSetBuilder = SyntaxSet::load_defaults_newlines().into_builder();

    let extra: &[(&str, &str)] = &[
        ("TypeScript", SYNTAX_TYPESCRIPT),
        ("TOML", SYNTAX_TOML),
        ("INI", SYNTAX_INI),
        ("Dockerfile", SYNTAX_DOCKERFILE),
        ("Kotlin", SYNTAX_KOTLIN),
        ("Swift", SYNTAX_SWIFT),
        ("PowerShell", SYNTAX_POWERSHELL),
        ("Protobuf", SYNTAX_PROTOBUF),
        ("GraphQL", SYNTAX_GRAPHQL),
        ("Terraform (HCL)", SYNTAX_HCL),
        ("Zig", SYNTAX_ZIG),
        ("Dart", SYNTAX_DART),
        ("CMake", SYNTAX_CMAKE),
        ("Nginx", SYNTAX_NGINX),
    ];

    for (name, yaml) in extra {
        match SyntaxDefinition::load_from_str(yaml, true, None) {
            Ok(def) => builder.add(def),
            Err(e) => {
                eprintln!("Warning: failed to load extra syntax '{}': {}", name, e);
            }
        }
    }

    builder.build()
}

const SYNTAX_TYPESCRIPT: &str = r#"%YAML 1.2
---
name: TypeScript
file_extensions: [ts, tsx, mts, cts]
scope: source.ts
contexts:
  main:
    - match: '//.*$'
      scope: comment.line.double-slash.ts
    - match: '/\*'
      scope: comment.block.ts
      push:
        - match: '\*/'
          scope: comment.block.ts
          pop: true
        - match: '.'
          scope: comment.block.ts
    - match: '`(?:\\.|[^`\\])*`'
      scope: string.quoted.template.ts
    - match: '"(?:\\.|[^"\\])*"'
      scope: string.quoted.double.ts
    - match: "'(?:\\\\.|[^'\\\\])*'"
      scope: string.quoted.single.ts
    - match: '@[A-Za-z_$][\w$]*'
      scope: meta.decorator.ts
    - match: '\b(?:abstract|as|asserts|async|await|break|case|catch|class|const|continue|debugger|declare|default|delete|do|else|enum|export|extends|finally|for|from|function|get|if|implements|import|in|infer|instanceof|interface|is|keyof|let|module|namespace|new|of|override|private|protected|public|readonly|return|satisfies|set|static|super|switch|this|throw|try|type|typeof|var|void|while|with|yield)\b'
      scope: keyword.control.ts
    - match: '\b(?:any|bigint|boolean|never|number|object|string|symbol|undefined|unknown|Promise|Record|Partial|Required|Readonly|Pick|Omit|Array|Map|Set|Date|RegExp|Error)\b'
      scope: entity.name.type.ts
    - match: '\b(?:true|false|null|NaN|Infinity)\b'
      scope: constant.language.ts
    - match: '\b0[xX][0-9a-fA-F_]+\b|\b0[bB][01_]+\b|\b\d[\d_]*(?:\.[\d_]+)?(?:[eE][+-]?\d+)?n?\b'
      scope: constant.numeric.ts
    - match: '\b([A-Za-z_$][\w$]*)\s*(?=\()'
      captures:
        1: entity.name.function.ts
    - match: '</?[A-Za-z][A-Za-z0-9._-]*|/?>'
      scope: entity.name.tag.tsx
    - match: '\b[A-Z][A-Za-z0-9_]*\b'
      scope: entity.name.type.ts
    - match: '===|!==|==|!=|<=|>=|=>|\?\?|\?\.|&&|\|\||[+\-*/%=&|^!~<>?:]'
      scope: keyword.operator.ts
"#;

const SYNTAX_TOML: &str = r#"%YAML 1.2
---
name: TOML
file_extensions: [toml]
scope: source.toml
contexts:
  main:
    - match: '#.*$'
      scope: comment.line.number-sign.toml
    - match: '^\s*\[\[?[^\]\n]+\]?\]'
      scope: entity.name.tag.toml
    - match: '"""(?:\\.|[^\\])*?"""'
      scope: string.quoted.triple.toml
    - match: '"(?:\\.|[^"\\])*"'
      scope: string.quoted.double.toml
    - match: "'[^']*'"
      scope: string.quoted.single.toml
    - match: '^\s*([A-Za-z0-9_.-]+)\s*(?==)'
      captures:
        1: entity.other.attribute-name.toml
    - match: '\b(?:true|false)\b'
      scope: constant.language.toml
    - match: '\b\d{4}-\d{2}-\d{2}(?:[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})?)?\b'
      scope: constant.numeric.date.toml
    - match: '\b0[xX][0-9a-fA-F_]+\b|\b[+-]?\d[\d_]*(?:\.[\d_]+)?(?:[eE][+-]?\d+)?\b'
      scope: constant.numeric.toml
    - match: '='
      scope: keyword.operator.toml
"#;

const SYNTAX_INI: &str = r#"%YAML 1.2
---
name: INI
file_extensions: [ini, cfg, conf, env, properties, editorconfig]
scope: source.ini
contexts:
  main:
    - match: '^[ \t]*[#;].*$'
      scope: comment.line.ini
    - match: '^\s*\[[^\]\n]+\]'
      scope: entity.name.tag.ini
    - match: '"(?:\\.|[^"\\])*"'
      scope: string.quoted.double.ini
    - match: "'(?:\\\\.|[^'\\\\])*'"
      scope: string.quoted.single.ini
    - match: '^\s*(export\s+)?([A-Za-z0-9_.-]+)\s*(=|:)'
      captures:
        1: keyword.control.ini
        2: entity.other.attribute-name.ini
        3: keyword.operator.ini
    - match: '\b(?:true|false|yes|no|on|off|null)\b'
      scope: constant.language.ini
    - match: '\b\d+(?:\.\d+)?\b'
      scope: constant.numeric.ini
"#;

const SYNTAX_DOCKERFILE: &str = r#"%YAML 1.2
---
name: Dockerfile
file_extensions: [dockerfile, Dockerfile, Containerfile]
scope: source.dockerfile
contexts:
  main:
    - match: '^\s*#.*$'
      scope: comment.line.number-sign.dockerfile
    - match: '(?i)^\s*(FROM|RUN|CMD|LABEL|MAINTAINER|EXPOSE|ENV|ADD|COPY|ENTRYPOINT|VOLUME|USER|WORKDIR|ARG|ONBUILD|STOPSIGNAL|HEALTHCHECK|SHELL)\b'
      scope: keyword.control.dockerfile
    - match: '(?i)\b(AS)\b'
      scope: keyword.control.dockerfile
    - match: '--[a-zA-Z0-9_-]+(?:=[^\s]+)?'
      scope: entity.other.attribute-name.dockerfile
    - match: '\$\{[^}]+\}|\$[A-Za-z_]\w*'
      scope: variable.other.dockerfile
    - match: '"(?:\\.|[^"\\])*"'
      scope: string.quoted.double.dockerfile
    - match: "'[^']*'"
      scope: string.quoted.single.dockerfile
    - match: '\b[a-z0-9._/-]+:[a-zA-Z0-9._-]+\b'
      scope: entity.name.type.dockerfile
    - match: '\b\d+\b'
      scope: constant.numeric.dockerfile
    - match: '&&|\|\||\\$'
      scope: keyword.operator.dockerfile
"#;

const SYNTAX_KOTLIN: &str = r#"%YAML 1.2
---
name: Kotlin
file_extensions: [kt, kts]
scope: source.kotlin
contexts:
  main:
    - match: '//.*$'
      scope: comment.line.double-slash.kotlin
    - match: '/\*'
      scope: comment.block.kotlin
      push:
        - match: '\*/'
          scope: comment.block.kotlin
          pop: true
        - match: '.'
          scope: comment.block.kotlin
    - match: '"(?:\\.|[^"\\])*"'
      scope: string.quoted.double.kotlin
    - match: "'(?:\\\\.|[^'\\\\])*'"
      scope: string.quoted.single.kotlin
    - match: '@[A-Za-z_]\w*'
      scope: meta.decorator.kotlin
    - match: '\b(?:abstract|actual|annotation|as|break|by|catch|class|companion|const|constructor|continue|crossinline|data|do|else|enum|expect|external|final|finally|for|fun|get|if|import|in|infix|init|inline|inner|interface|internal|is|lateinit|noinline|object|open|operator|out|override|package|private|protected|public|reified|return|sealed|set|super|suspend|tailrec|this|throw|try|typealias|val|var|vararg|when|where|while)\b'
      scope: keyword.control.kotlin
    - match: '\b(?:true|false|null)\b'
      scope: constant.language.kotlin
    - match: '\b(?:Any|Unit|Nothing|Boolean|Byte|Short|Int|Long|Float|Double|Char|String|List|MutableList|Map|MutableMap|Set|MutableSet|Pair|Triple|Result|Sequence)\b'
      scope: entity.name.type.kotlin
    - match: '\b0[xX][0-9a-fA-F_]+\b|\b\d[\d_]*(?:\.[\d_]+)?[fFdDlL]?\b'
      scope: constant.numeric.kotlin
    - match: '\b([a-z_]\w*)\s*(?=\()'
      captures:
        1: entity.name.function.kotlin
    - match: '\b[A-Z][A-Za-z0-9_]*\b'
      scope: entity.name.type.kotlin
    - match: '==|!=|<=|>=|->|\?:|!!|\.\.|&&|\|\||[+\-*/%=&|^!<>]'
      scope: keyword.operator.kotlin
"#;

const SYNTAX_SWIFT: &str = r#"%YAML 1.2
---
name: Swift
file_extensions: [swift]
scope: source.swift
contexts:
  main:
    - match: '//.*$'
      scope: comment.line.double-slash.swift
    - match: '/\*'
      scope: comment.block.swift
      push:
        - match: '\*/'
          scope: comment.block.swift
          pop: true
        - match: '.'
          scope: comment.block.swift
    - match: '"(?:\\.|[^"\\])*"'
      scope: string.quoted.double.swift
    - match: '@[A-Za-z_]\w*|#[A-Za-z_]\w*'
      scope: meta.preprocessor.swift
    - match: '\b(?:actor|any|as|associatedtype|async|await|break|case|catch|class|continue|default|defer|deinit|do|else|enum|extension|fallthrough|fileprivate|for|func|guard|if|import|in|indirect|infix|init|inout|internal|is|isolated|lazy|let|mutating|nonisolated|nonmutating|open|operator|optional|override|postfix|prefix|private|protocol|public|repeat|required|rethrows|return|self|Self|some|static|struct|subscript|super|switch|throw|throws|try|typealias|unowned|var|weak|where|while)\b'
      scope: keyword.control.swift
    - match: '\b(?:true|false|nil)\b'
      scope: constant.language.swift
    - match: '\b(?:Int|Int8|Int16|Int32|Int64|UInt|Float|Double|Bool|String|Character|Array|Dictionary|Set|Optional|Result|Error|Void|Any|AnyObject|Data|URL|Date)\b'
      scope: entity.name.type.swift
    - match: '\b0[xX][0-9a-fA-F_]+\b|\b\d[\d_]*(?:\.[\d_]+)?\b'
      scope: constant.numeric.swift
    - match: '\b([a-z_]\w*)\s*(?=\()'
      captures:
        1: entity.name.function.swift
    - match: '\b[A-Z][A-Za-z0-9_]*\b'
      scope: entity.name.type.swift
    - match: '==|!=|<=|>=|->|\?\?|\.\.\.|\.\.<|&&|\|\||[+\-*/%=&|^!<>?]'
      scope: keyword.operator.swift
"#;

const SYNTAX_POWERSHELL: &str = r#"%YAML 1.2
---
name: PowerShell
file_extensions: [ps1, psm1, psd1]
scope: source.powershell
contexts:
  main:
    - match: '#.*$'
      scope: comment.line.number-sign.powershell
    - match: '"(?:`.|[^"`])*"'
      scope: string.quoted.double.powershell
    - match: "'[^']*'"
      scope: string.quoted.single.powershell
    - match: '\$[A-Za-z_][\w:]*'
      scope: variable.other.powershell
    - match: '(?i)\b(?:begin|break|catch|class|continue|data|do|dynamicparam|else|elseif|end|enum|exit|filter|finally|for|foreach|from|function|if|in|param|process|return|switch|throw|trap|try|until|using|while|workflow)\b'
      scope: keyword.control.powershell
    - match: '(?i)-(?:eq|ne|gt|ge|lt|le|like|notlike|match|notmatch|contains|in|and|or|not|band|bor|is|as|f)\b'
      scope: keyword.operator.powershell
    - match: '\b[A-Z][a-z]+-[A-Z][A-Za-z0-9]+\b'
      scope: entity.name.function.powershell
    - match: '\[[A-Za-z0-9_.]+\]'
      scope: entity.name.type.powershell
    - match: '\b0[xX][0-9a-fA-F]+\b|\b\d+(?:\.\d+)?\b'
      scope: constant.numeric.powershell
"#;

const SYNTAX_PROTOBUF: &str = r#"%YAML 1.2
---
name: Protobuf
file_extensions: [proto]
scope: source.proto
contexts:
  main:
    - match: '//.*$'
      scope: comment.line.double-slash.proto
    - match: '/\*'
      scope: comment.block.proto
      push:
        - match: '\*/'
          scope: comment.block.proto
          pop: true
        - match: '.'
          scope: comment.block.proto
    - match: '"(?:\\.|[^"\\])*"'
      scope: string.quoted.double.proto
    - match: '\b(?:syntax|edition|package|import|public|weak|option|message|enum|service|rpc|returns|stream|oneof|map|reserved|extensions|extend|repeated|optional|required|to|max)\b'
      scope: keyword.control.proto
    - match: '\b(?:double|float|int32|int64|uint32|uint64|sint32|sint64|fixed32|fixed64|sfixed32|sfixed64|bool|string|bytes)\b'
      scope: entity.name.type.proto
    - match: '\b(?:true|false)\b'
      scope: constant.language.proto
    - match: '\b\d+\b'
      scope: constant.numeric.proto
    - match: '\b[A-Z][A-Za-z0-9_]*\b'
      scope: entity.name.type.proto
    - match: '[=<>]'
      scope: keyword.operator.proto
"#;

const SYNTAX_GRAPHQL: &str = r#"%YAML 1.2
---
name: GraphQL
file_extensions: [graphql, gql]
scope: source.graphql
contexts:
  main:
    - match: '#.*$'
      scope: comment.line.number-sign.graphql
    - match: '"(?:\\.|[^"\\])*"'
      scope: string.quoted.double.graphql
    - match: '@[A-Za-z_]\w*'
      scope: meta.decorator.graphql
    - match: '\$[A-Za-z_]\w*'
      scope: variable.other.graphql
    - match: '\b(?:query|mutation|subscription|fragment|on|type|interface|union|enum|input|scalar|schema|extend|directive|implements|repeatable)\b'
      scope: keyword.control.graphql
    - match: '\b(?:Int|Float|String|Boolean|ID)\b'
      scope: entity.name.type.graphql
    - match: '\b(?:true|false|null)\b'
      scope: constant.language.graphql
    - match: '\b\d+(?:\.\d+)?\b'
      scope: constant.numeric.graphql
    - match: '\b[A-Z][A-Za-z0-9_]*\b'
      scope: entity.name.type.graphql
"#;

const SYNTAX_HCL: &str = r#"%YAML 1.2
---
name: Terraform (HCL)
file_extensions: [tf, tfvars, hcl]
scope: source.hcl
contexts:
  main:
    - match: '(?:#|//).*$'
      scope: comment.line.hcl
    - match: '/\*'
      scope: comment.block.hcl
      push:
        - match: '\*/'
          scope: comment.block.hcl
          pop: true
        - match: '.'
          scope: comment.block.hcl
    - match: '"(?:\\.|[^"\\])*"'
      scope: string.quoted.double.hcl
    - match: '\b(?:resource|data|variable|output|locals|module|provider|terraform|backend|required_providers|lifecycle|dynamic|for_each|count|for|in|if|else)\b'
      scope: keyword.control.hcl
    - match: '\b(?:string|number|bool|list|set|map|object|tuple|any)\b'
      scope: entity.name.type.hcl
    - match: '\b(?:true|false|null)\b'
      scope: constant.language.hcl
    - match: '\b([a-z_]\w*)\s*(?=\()'
      captures:
        1: entity.name.function.hcl
    - match: '\b\d+(?:\.\d+)?\b'
      scope: constant.numeric.hcl
    - match: '==|!=|<=|>=|=>|&&|\|\||[=+\-*/?:]'
      scope: keyword.operator.hcl
"#;

const SYNTAX_ZIG: &str = r#"%YAML 1.2
---
name: Zig
file_extensions: [zig]
scope: source.zig
contexts:
  main:
    - match: '//.*$'
      scope: comment.line.double-slash.zig
    - match: '"(?:\\.|[^"\\])*"'
      scope: string.quoted.double.zig
    - match: "'(?:\\\\.|[^'\\\\])*'"
      scope: string.quoted.single.zig
    - match: '@[A-Za-z_]\w*'
      scope: meta.preprocessor.zig
    - match: '\b(?:addrspace|align|allowzero|and|anyframe|anytype|asm|async|await|break|callconv|catch|comptime|const|continue|defer|else|enum|errdefer|error|export|extern|fn|for|if|inline|linksection|noalias|noinline|nosuspend|opaque|or|orelse|packed|pub|resume|return|struct|suspend|switch|test|threadlocal|try|union|unreachable|usingnamespace|var|volatile|while)\b'
      scope: keyword.control.zig
    - match: '\b(?:bool|void|noreturn|type|anyerror|comptime_int|comptime_float|usize|isize|f16|f32|f64|f128|[iu]\d+|c_int|c_uint|c_char)\b'
      scope: entity.name.type.zig
    - match: '\b(?:true|false|null|undefined)\b'
      scope: constant.language.zig
    - match: '\b0[xX][0-9a-fA-F_]+\b|\b0[bB][01_]+\b|\b\d[\d_]*(?:\.[\d_]+)?\b'
      scope: constant.numeric.zig
    - match: '\b([a-z_]\w*)\s*(?=\()'
      captures:
        1: entity.name.function.zig
    - match: '==|!=|<=|>=|=>|\.\.|[+\-*/%=&|^!<>?]'
      scope: keyword.operator.zig
"#;

const SYNTAX_DART: &str = r#"%YAML 1.2
---
name: Dart
file_extensions: [dart]
scope: source.dart
contexts:
  main:
    - match: '//.*$'
      scope: comment.line.double-slash.dart
    - match: '/\*'
      scope: comment.block.dart
      push:
        - match: '\*/'
          scope: comment.block.dart
          pop: true
        - match: '.'
          scope: comment.block.dart
    - match: '"(?:\\.|[^"\\])*"'
      scope: string.quoted.double.dart
    - match: "'(?:\\\\.|[^'\\\\])*'"
      scope: string.quoted.single.dart
    - match: '@[A-Za-z_]\w*'
      scope: meta.decorator.dart
    - match: '\b(?:abstract|as|assert|async|await|base|break|case|catch|class|const|continue|covariant|default|deferred|do|dynamic|else|enum|export|extends|extension|external|factory|final|finally|for|Function|get|hide|if|implements|import|in|interface|is|late|library|mixin|new|on|operator|part|required|rethrow|return|sealed|set|show|static|super|switch|sync|this|throw|try|typedef|var|void|when|while|with|yield)\b'
      scope: keyword.control.dart
    - match: '\b(?:true|false|null)\b'
      scope: constant.language.dart
    - match: '\b(?:int|double|num|bool|String|List|Map|Set|Future|Stream|Object|Iterable|Duration|DateTime|Widget|BuildContext|State)\b'
      scope: entity.name.type.dart
    - match: '\b0[xX][0-9a-fA-F]+\b|\b\d+(?:\.\d+)?\b'
      scope: constant.numeric.dart
    - match: '\b([a-z_]\w*)\s*(?=\()'
      captures:
        1: entity.name.function.dart
    - match: '\b[A-Z][A-Za-z0-9_]*\b'
      scope: entity.name.type.dart
    - match: '==|!=|<=|>=|=>|\?\?|\.\.|&&|\|\||[+\-*/%=&|^!<>?]'
      scope: keyword.operator.dart
"#;

const SYNTAX_CMAKE: &str = r#"%YAML 1.2
---
name: CMake
file_extensions: [cmake, CMakeLists.txt]
scope: source.cmake
contexts:
  main:
    - match: '#.*$'
      scope: comment.line.number-sign.cmake
    - match: '"(?:\\.|[^"\\])*"'
      scope: string.quoted.double.cmake
    - match: '\$\{[^}]+\}'
      scope: variable.other.cmake
    - match: '(?i)\b(?:if|elseif|else|endif|foreach|endforeach|while|endwhile|function|endfunction|macro|endmacro|return|break|continue)\b'
      scope: keyword.control.cmake
    - match: '\b([A-Za-z_]\w*)\s*(?=\()'
      captures:
        1: entity.name.function.cmake
    - match: '\b(?:ON|OFF|TRUE|FALSE|PUBLIC|PRIVATE|INTERFACE|REQUIRED|OPTIONAL|STATIC|SHARED|MODULE)\b'
      scope: constant.language.cmake
"#;

const SYNTAX_NGINX: &str = r#"%YAML 1.2
---
name: Nginx
file_extensions: [nginx]
scope: source.nginx
contexts:
  main:
    - match: '#.*$'
      scope: comment.line.number-sign.nginx
    - match: '"(?:\\.|[^"\\])*"'
      scope: string.quoted.double.nginx
    - match: "'[^']*'"
      scope: string.quoted.single.nginx
    - match: '\$[A-Za-z_]\w*'
      scope: variable.other.nginx
    - match: '\b(?:events|http|server|location|upstream|stream|mail|if|map|geo|types|limit_except)\b'
      scope: keyword.control.nginx
    - match: '\b(?:listen|server_name|root|index|proxy_pass|proxy_set_header|try_files|return|rewrite|include|ssl_certificate|ssl_certificate_key|access_log|error_log|gzip|keepalive_timeout|worker_processes|worker_connections|add_header|client_max_body_size)\b'
      scope: entity.name.function.nginx
    - match: '\b(?:on|off|default_server|permanent|redirect|break|last)\b'
      scope: constant.language.nginx
    - match: '\b\d+[kKmMgGsShHdD]?\b'
      scope: constant.numeric.nginx
"#;
