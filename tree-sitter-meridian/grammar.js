module.exports = grammar({
  name: "meridian",

  extras: ($) => [/\s/, $.line_comment, $.block_comment],

  word: ($) => $.identifier,

  rules: {
    source_file: ($) => repeat($._item),

    _item: ($) =>
      choice(
        $.import_statement,
        $.function_definition,
        $.struct_definition,
        $.enum_definition,
        $.trait_definition,
        $.impl_block,
        $.statement
      ),

    attribute: ($) => seq("#", "[", /[^\]]*/, "]"),

    import_statement: ($) => seq("import", $.string_literal, ";"),

    function_definition: ($) =>
      seq(
        repeat($.attribute),
        optional("async"),
        "fn",
        field("name", $.identifier),
        optional($.type_parameters),
        $.parameter_list,
        optional(seq("->", field("return_type", $.type))),
        $.block
      ),

    struct_definition: ($) =>
      seq(
        "struct",
        field("name", $.type_identifier),
        optional($.type_parameters),
        "{",
        commaSep($.field_declaration),
        "}"
      ),

    enum_definition: ($) =>
      seq(
        "enum",
        field("name", $.type_identifier),
        optional($.type_parameters),
        "{",
        commaSep($.enum_variant),
        "}"
      ),

    trait_definition: ($) =>
      seq("trait", field("name", $.type_identifier), "{", repeat($.function_definition), "}"),

    impl_block: ($) =>
      seq(
        "impl",
        optional(seq(field("trait", $.type_identifier), "for")),
        field("type", $.type_identifier),
        "{",
        repeat($.function_definition),
        "}"
      ),

    type_parameters: ($) => seq("<", commaSep1($.type_identifier), ">"),

    parameter_list: ($) => seq("(", commaSep(choice($.self_parameter, $.parameter)), ")"),
    self_parameter: () => "self",
    parameter: ($) => seq(field("name", $.identifier), ":", field("type", $.type)),
    field_declaration: ($) => seq(field("name", $.identifier), ":", field("type", $.type)),

    enum_variant: ($) =>
      seq(field("name", $.type_identifier), optional(seq("(", commaSep1($.type), ")"))),

    type: ($) =>
      choice(
        $.type_identifier,
        $.generic_type,
        $.array_type,
        $.tuple_type,
        $.function_type
      ),

    generic_type: ($) => seq($.type_identifier, "<", commaSep1($.type), ">"),
    array_type: ($) => seq("[", $.type, "]"),
    tuple_type: ($) => seq("(", commaSep1($.type), ")"),
    function_type: ($) => seq("fn", "(", commaSep($.type), ")", "->", $.type),

    block: ($) => seq("{", repeat($.statement), "}"),

    statement: ($) =>
      choice(
        $.let_statement,
        $.return_statement,
        $.while_statement,
        $.for_statement,
        $.break_statement,
        $.continue_statement,
        $.expression_statement
      ),

    let_statement: ($) =>
      seq(
        "let",
        optional("mut"),
        field("pattern", choice($.identifier, $.tuple_pattern)),
        optional(seq(":", $.type)),
        "=",
        field("value", $.expression),
        ";"
      ),

    tuple_pattern: ($) => seq("(", commaSep1($.identifier), ")"),
    return_statement: ($) => seq("return", optional($.expression), ";"),
    while_statement: ($) => seq("while", $.expression, $.block),
    for_statement: ($) => seq("for", $.identifier, "in", $.expression, $.block),
    break_statement: () => seq("break", ";"),
    continue_statement: () => seq("continue", ";"),
    expression_statement: ($) => seq($.expression, optional(";")),

    expression: ($) =>
      choice(
        $.if_expression,
        $.match_expression,
        $.unsafe_block,
        $.closure_expression,
        $.binary_expression,
        $.unary_expression,
        $.cast_expression,
        $.try_expression,
        $.call_expression,
        $.method_call_expression,
        $.field_expression,
        $.index_expression,
        $.range_expression,
        $.array_literal,
        $.tuple_literal,
        $.f_string_literal,
        $.string_literal,
        $.number_literal,
        $.boolean_literal,
        $.identifier,
        $.type_identifier,
        $.block
      ),

    if_expression: ($) =>
      seq("if", $.expression, $.block, optional(seq("else", choice($.block, $.if_expression)))),

    match_expression: ($) =>
      seq("match", $.expression, "{", repeat($.match_arm), "}"),

    match_arm: ($) =>
      seq(field("pattern", $.pattern), "=>", choice($.block, seq($.expression, ","))),

    pattern: ($) =>
      choice(
        "_",
        $.identifier,
        $.number_literal,
        $.string_literal,
        $.boolean_literal,
        seq($.type_identifier, "::", $.type_identifier, optional(seq("(", commaSep($.identifier), ")")))
      ),

    unsafe_block: ($) => seq("unsafe", $.block),

    closure_expression: ($) =>
      seq(
        "|",
        commaSep(seq($.identifier, optional(seq(":", $.type)))),
        "|",
        optional(seq("->", $.type)),
        choice($.block, $.expression)
      ),

    binary_expression: ($) =>
      prec.left(
        1,
        seq(
          $.expression,
          choice("+", "-", "*", "/", "==", "!=", "<", "<=", ">", ">=", "&&", "||", "="),
          $.expression
        )
      ),

    unary_expression: ($) => prec.right(2, seq(choice("-", "!", "await", "spawn"), $.expression)),
    cast_expression: ($) => prec.left(2, seq($.expression, "as", $.type)),
    try_expression: ($) => prec.left(3, seq($.expression, "?")),
    call_expression: ($) => prec.left(3, seq($.expression, "(", commaSep($.expression), ")")),
    method_call_expression: ($) =>
      prec.left(3, seq($.expression, ".", $.identifier, "(", commaSep($.expression), ")")),
    field_expression: ($) => prec.left(3, seq($.expression, ".", choice($.identifier, /[0-9]+/))),
    index_expression: ($) => prec.left(3, seq($.expression, "[", $.expression, "]")),
    range_expression: ($) => prec.left(1, seq($.expression, "..", $.expression)),

    array_literal: ($) => seq("[", commaSep($.expression), "]"),
    tuple_literal: ($) => seq("(", $.expression, ",", commaSep($.expression), ")"),

    f_string_literal: () => /f"([^"\\]|\\.)*"/,
    string_literal: () => /"([^"\\]|\\.)*"/,
    number_literal: () => /\b(0x[0-9a-fA-F_]+|0b[01_]+|0o[0-7_]+|\d[\d_]*(\.[\d_]+)?)\b/,
    boolean_literal: () => choice("true", "false"),

    identifier: () => /[a-z_][a-zA-Z0-9_]*/,
    type_identifier: () => /[A-Z][a-zA-Z0-9_]*/,

    line_comment: () => token(seq("//", /.*/)),
    block_comment: () => token(seq("/*", /[^*]*\*+([^/*][^*]*\*+)*/, "/")),
  },
});

function commaSep(rule) {
  return optional(commaSep1(rule));
}

function commaSep1(rule) {
  return seq(rule, repeat(seq(",", rule)), optional(","));
}
