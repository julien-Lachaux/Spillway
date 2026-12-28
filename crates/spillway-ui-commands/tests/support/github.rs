//! A fake GitHub: `curl` answers from the files of `github/`, a release from those of `release/`,
//! and the keychain is a file. Creating a repository brings in the answers of `created/`.

use serde_json::Value;

use crate::home::Home;

pub fn fakes(home: &Home) {
    home.program(
        "curl",
        "case \"$*\" in *' --url '*) for url; do :; done\n\
         cat \"$HOME/release/${url##*/}\" 2>/dev/null && exit\n\
         echo 'curl: (22) The requested URL returned error: 404' >&2; exit 22 ;; esac\n\
         config=$(cat)\n\
         url=$(printf '%s\\n' \"$config\" | sed -n 's/^url = \"https:\\/\\/\\(.*\\)\"$/\\1/p')\n\
         method=GET\n\
         case \"$config\" in *data-binary*) method=POST ;; esac\n\
         name=$(printf '%s %s' \"$method\" \"${url%%\\?*}\" | tr ' /' '__')\n\
         printf '%s\\n' \"$name\" >> \"$HOME/calls\"\n\
         printf '%s\\n' \"$config\" >> \"$HOME/asked\"\n\
         case \"$name\" in POST*_repos) cp \"$HOME\"/created/* \"$HOME/github/\" 2>/dev/null ;; esac\n\
         if [ -f \"$HOME/github/$name\" ]; then\n\
         cat \"$HOME/github/$name\"; printf '\\n'\n\
         cat \"$HOME/github/$name.status\" 2>/dev/null || printf 200\n\
         else printf '{\"message\":\"Not Found\"}\\n404'; fi",
    );
    home.program(
        "secret-tool",
        "for account; do :; done\n\
         f=\"$HOME/keychain\"; [ \"$account\" = github ] || f=\"$f.$account\"\n\
         case \"$1\" in\n\
         store) cat > \"$f\" ;;\n\
         lookup) cat \"$f\" 2>/dev/null ;;\n\
         clear) rm -f \"$f\" ;;\n\
         esac",
    );
}

/// What GitHub answers to `call`, a method and an address without its scheme nor its query.
pub fn api(home: &Home, call: &str, status: u16, body: Value) {
    let name = call.replace([' ', '/'], "_");
    home.write(&format!("github/{name}"), &body.to_string());
    home.write(&format!("github/{name}.status"), &status.to_string());
}
