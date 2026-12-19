# cpui-desktop

What a desktop program gets from the system, for [CPUI](https://github.com/DEEIX-AI/cpui)
applications. `SingleInstance` keeps an application to one running process: a launch that finds
another one running hands it the arguments it was started with and exits, and the one running
reads them to open a file in its window, or to bring the window forward. `GlobalShortcuts`
registers shortcuts that work whichever application has the keyboard, and reports each press.
`Tray` puts an icon with a menu in the menu bar or the notification area.

| Platform | How the running instance is found |
|---|---|
| macOS, Linux and BSD | A lock on a file and a Unix socket, in the user's own directory |
| Windows | A named pipe that other users cannot write to |
| Android, iOS, the web | Not needed: the system runs one instance |

```rust,no_run
use cpui::{App, AppControl, Options, Ui, Window};
use cpui_desktop::{Acquired, SingleInstance};

struct Notes {
    instance: SingleInstance,
    opened: Vec<String>,
}

impl App for Notes {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        for path in &self.opened {
            ui.text(path);
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.instance.wake_with(app.waker());
        for activation in self.instance.activations() {
            let paths = activation.args().iter().map(|arg| arg.to_string_lossy());
            self.opened.extend(paths.map(String::from));
            app.focus_window(Window::MAIN);
        }
    }
}

fn main() -> Result<(), cpui::Error> {
    let instance = match SingleInstance::acquire("com.example.notes") {
        Ok(Acquired::Held(instance)) => instance,
        Ok(Acquired::Forwarded) => return Ok(()),
        Err(error) => panic!("cannot tell whether another instance runs: {error}"),
    };
    cpui::run(Options::new("Notes"), Notes { instance, opened: Vec::new() })
}
```

Call `SingleInstance::acquire` first in `main`, and keep the `SingleInstance` for as long as the
program runs. The [desktop guide](https://github.com/DEEIX-AI/cpui/blob/main/docs/desktop.md)
covers what a later launch hands over, errors, and each platform.

Licensed under Apache-2.0. The license does not cover the CPUI name or logo; see
[TRADEMARKS.md](https://github.com/DEEIX-AI/cpui/blob/main/TRADEMARKS.md).
