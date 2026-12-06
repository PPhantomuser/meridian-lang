use meridian_parser::Parser;
use meridian_lexer::Lexer;

fn main() {
    let source = match std::env::args().nth(1) {
        Some(path) => std::fs::read_to_string(&path).expect("Failed to read file"),
        None => include_str!("../../../../examples/kitchen_sink.mer").to_string(),
    };
    let mut lexer = Lexer::new(&source);
    let mut tokens = Vec::new();
    loop {
        let tok = lexer.next_token();
        tokens.push(tok.clone());
        if tok.kind == meridian_lexer::TokenKind::EOF { break; }
    }
    println!("Tokens: {:#?}", tokens);
    let lexer = Lexer::new(&source);
    let mut parser = Parser::new(lexer);
    let program = parser.parse_program();
    println!("Program: {:#?}", program);
    for d in &parser.diagnostics {
        println!("Diag: {:#?}", d);
    }
}
