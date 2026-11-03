# XKCD Viewer

A simple GTK4-based application that fetches and displays the latest [XKCD](https://www.xkcd.com) comic in a window.

<img src="https://imgs.xkcd.com/comics/cron_mail_2x.png" style="padding: 10px; color: white; background-color: white;" />

As simple as:

```bash
cargo build --release
```

The compiled binary will be available at `./target/release/xkcd-viewer`.

```bash
cargo run --release
```

Press any key to close the window. If the comic cannot be fetched or decoded,
the app shows the bundled offline comic instead. To preview that comic directly:

```bash
cargo run --release -- --offline
```

I personally add the following to my Niri configuration:

```
window-rule {
    match app-id="com.xkcd.viewer"
    open-floating true
}
...
spawn-at-startup "xkcd-viewer"
```

### Note
Application built with few iterations with Github Copilot, and is not intended
to be a production-ready application. It is meant to be a simple example of how
to use GTK4 and Rust to create a desktop application.