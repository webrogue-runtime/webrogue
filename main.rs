use webrogue_cli_goodies::error;

fn main() {
    let result = webrogue_cli::main();

    if let Err(err) = result {
        if webrogue_cli_goodies::is_json_api_enabled() {
            let mut error_text = String::new();
            let mut is_first = true;
            for err in err.chain() {
                if is_first {
                    error_text += &err.to_string();
                } else {
                    error_text += &format!("\nCaused by: {}", err);
                }
                is_first = false;
            }
            error(&error_text);
        } else {
            // that "Caused by" chain may confuse non-Rust users,
            // so lets print many errors instead and confuse everyone
            for err in err.chain().rev() {
                error(&err.to_string());
            }
        }

        std::process::exit(1)
    }
}
