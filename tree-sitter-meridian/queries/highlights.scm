; Keywords
[
  "fn"
  "let"
  "mut"
  "struct"
  "enum"
  "trait"
  "impl"
  "if"
  "else"
  "while"
  "for"
  "in"
  "match"
  "return"
  "break"
  "continue"
  "async"
  "await"
  "spawn"
  "unsafe"
  "import"
  "as"
] @keyword

(self_parameter) @variable.builtin

; Types
(type_identifier) @type

; Functions
(function_definition name: (identifier) @function)
(call_expression (identifier) @function.call)
(method_call_expression (identifier) @function.method)

; Attributes
(attribute) @attribute

; Literals & Comments
(string_literal) @string
(f_string_literal) @string.special
(number_literal) @number
(boolean_literal) @constant.builtin
(line_comment) @comment
(block_comment) @comment

; Operators
[
  "+"
  "-"
  "*"
  "/"
  "=="
  "!="
  "<"
  "<="
  ">"
  ">="
  "&&"
  "||"
  "=>"
  "->"
  ".."
  "?"
] @operator
