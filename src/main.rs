use glib::Propagation;
use gtk::gdk_pixbuf::{Pixbuf, PixbufLoader};
use gtk::prelude::*;
use gtk::{
    Application, ApplicationWindow, Box as GtkBox, CssProvider, EventControllerKey, Label, Picture,
};
use scraper::{Html, Selector};
use std::error::Error;
use std::time::Duration;
use tokio::runtime::{Handle, Runtime};

const APP_ID: &str = "com.xkcd.viewer";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const OFFLINE_IMAGE: &[u8] = include_bytes!("../assets/offline.jpg");

fn main() -> Result<(), Box<dyn Error>> {
    let runtime = Runtime::new()?;
    let runtime_handle = runtime.handle().clone();
    let app = Application::new(Some(APP_ID), Default::default());
    let (app_args, show_offline_preview) = parse_args(std::env::args());

    app.connect_activate(move |app| {
        build_ui(app, runtime_handle.clone(), show_offline_preview);
    });

    app.run_with_args(&app_args);
    Ok(())
}

fn parse_args(args: impl IntoIterator<Item = String>) -> (Vec<String>, bool) {
    let mut app_args = Vec::new();
    let mut show_offline_preview = false;
    for arg in args {
        if arg == "--offline" {
            show_offline_preview = true;
        } else {
            app_args.push(arg);
        }
    }

    (app_args, show_offline_preview)
}

fn build_ui(app: &Application, runtime: Handle, show_offline_preview: bool) {
    let window = ApplicationWindow::builder()
        .application(app)
        .title("Latest XKCD Comic")
        .build();

    window.connect_close_request(|window| {
        window.destroy();
        glib::Propagation::Proceed
    });

    // Set window background to white
    let css_provider = CssProvider::new();
    css_provider.load_from_data("window { background: white; }");
    window
        .style_context()
        .add_provider(&css_provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);

    let picture = Picture::new();
    picture.set_can_shrink(true);
    picture.set_hexpand(true);
    picture.set_vexpand(true);

    // Create a box with 20px margin around the picture
    let padding_box = GtkBox::new(gtk::Orientation::Vertical, 0);
    padding_box.set_margin_top(20);
    padding_box.set_margin_bottom(20);
    padding_box.set_margin_start(20);
    padding_box.set_margin_end(20);
    padding_box.set_hexpand(true);
    padding_box.set_vexpand(true);

    padding_box.append(&picture);

    window.set_child(Some(&padding_box));

    // Add keyboard event handler to close window on any keypress
    let key_controller = EventControllerKey::new();
    let window_clone = window.clone();
    key_controller.connect_key_pressed(move |_controller, _keyval, _keycode, _state| {
        window_clone.close();
        Propagation::Stop
    });
    window.add_controller(key_controller);

    let picture = picture.clone();
    let window = window.clone();
    glib::spawn_future_local(async move {
        let result = if show_offline_preview {
            decode_image(OFFLINE_IMAGE)
        } else {
            let result = match runtime.spawn(fetch_latest_xkcd()).await {
                Ok(result) => result.map_err(|error| error.to_string()),
                Err(error) => Err(format!("Comic request task failed: {error}")),
            }
            .and_then(|image_data| decode_image(&image_data));

            match result {
                Ok(pixbuf) => Ok(pixbuf),
                Err(error) => {
                    eprintln!("Error loading comic: {error}");
                    decode_image(OFFLINE_IMAGE).map_err(|fallback_error| {
                        format!("{error}; unable to load offline comic: {fallback_error}")
                    })
                }
            }
        };

        match result {
            Ok(pixbuf) => present_comic(&window, &picture, &pixbuf),
            Err(error) => {
                eprintln!("Error displaying comic: {error}");
                present_error(&window, &error);
            }
        }
    });
}

fn present_comic(window: &ApplicationWindow, picture: &Picture, pixbuf: &Pixbuf) {
    let width = pixbuf.width() + 40;
    let height = pixbuf.height() + 40;
    picture.set_pixbuf(Some(pixbuf));
    window.set_default_size(width, height);
    window.present();
}

fn present_error(window: &ApplicationWindow, message: &str) {
    let label = Label::new(Some(&format!(
        "Unable to load the latest XKCD comic.\n\n{message}"
    )));
    label.set_wrap(true);
    label.set_max_width_chars(60);

    let content = GtkBox::new(gtk::Orientation::Vertical, 0);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);
    content.append(&label);

    window.set_child(Some(&content));
    window.set_default_size(480, 160);
    window.present();
}

fn decode_image(image_data: &[u8]) -> Result<Pixbuf, String> {
    let loader = PixbufLoader::new();
    loader
        .write(image_data)
        .map_err(|error| error.to_string())?;
    loader.close().map_err(|error| error.to_string())?;
    loader
        .pixbuf()
        .ok_or_else(|| "Image decoder did not produce an image".to_owned())
}

async fn fetch_latest_xkcd() -> Result<Vec<u8>, Box<dyn Error + Send + Sync>> {
    let client = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .build()?;
    let resp = client
        .get("https://xkcd.com/")
        .send()
        .await?
        .error_for_status()?;
    let body = resp.text().await?;
    let img_src = {
        let document = Html::parse_document(&body);
        let img_selector = Selector::parse(r#"div#comic img"#).unwrap();
        document
            .select(&img_selector)
            .next()
            .ok_or("Comic image not found")?
            .value()
            .attr("src")
            .ok_or("Image source not found")?
            .to_owned()
    };

    let img_url = resolve_image_url(&img_src);
    Ok(fetch_comic_image(&client, &img_url).await?)
}

fn resolve_image_url(img_src: &str) -> String {
    if let Some(url) = img_src.strip_prefix("//") {
        format!("https://{url}")
    } else if img_src.starts_with('/') {
        format!("https://xkcd.com{img_src}")
    } else {
        img_src.to_owned()
    }
}

fn high_resolution_url(image_url: &str) -> Option<String> {
    image_url
        .strip_suffix(".png")
        .map(|stem| format!("{stem}_2x.png"))
}

async fn fetch_comic_image(
    client: &reqwest::Client,
    image_url: &str,
) -> Result<Vec<u8>, reqwest::Error> {
    if let Some(high_res_url) = high_resolution_url(image_url) {
        if let Ok(image_data) = download_image(client, &high_res_url).await {
            return Ok(image_data);
        }
    }

    download_image(client, image_url).await
}

async fn download_image(
    client: &reqwest::Client,
    image_url: &str,
) -> Result<Vec<u8>, reqwest::Error> {
    let response = client.get(image_url).send().await?.error_for_status()?;
    Ok(response.bytes().await?.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn resolves_xkcd_image_urls() {
        assert_eq!(
            resolve_image_url("//imgs.xkcd.com/comics/comic.png"),
            "https://imgs.xkcd.com/comics/comic.png"
        );
        assert_eq!(
            resolve_image_url("/comics/comic.png"),
            "https://xkcd.com/comics/comic.png"
        );
        assert_eq!(
            resolve_image_url("https://example.com/comic.png"),
            "https://example.com/comic.png"
        );
        assert_eq!(
            high_resolution_url("https://imgs.xkcd.com/comics/comic.png"),
            Some("https://imgs.xkcd.com/comics/comic_2x.png".to_owned())
        );
        assert_eq!(high_resolution_url("https://example.com/comic.gif"), None);
    }

    #[test]
    fn bundled_offline_comic_decodes() {
        let pixbuf = decode_image(OFFLINE_IMAGE).unwrap();

        assert_eq!(pixbuf.width(), 1024);
        assert_eq!(pixbuf.height(), 559);
    }

    #[test]
    fn offline_preview_flag_is_removed_before_gtk_argument_parsing() {
        let (app_args, show_offline_preview) = parse_args([
            "xkcd-viewer".to_owned(),
            "--offline".to_owned(),
            "--display".to_owned(),
        ]);

        assert_eq!(app_args, ["xkcd-viewer", "--display"]);
        assert!(show_offline_preview);
    }

    #[test]
    fn falls_back_to_original_image_when_high_resolution_is_unavailable() {
        let (image_url, server) = mock_server(
            "/comic.png",
            vec![(404, b"not found"), (200, b"original image")],
        );
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let runtime = Runtime::new().unwrap();

        let image_data = runtime
            .block_on(fetch_comic_image(&client, &image_url))
            .unwrap();
        server.join().unwrap();

        assert_eq!(image_data, b"original image");
    }

    #[test]
    fn returns_an_error_for_unsuccessful_original_image_response() {
        let (image_url, server) = mock_server("/comic.gif", vec![(503, b"service unavailable")]);
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let runtime = Runtime::new().unwrap();

        let error = runtime
            .block_on(fetch_comic_image(&client, &image_url))
            .unwrap_err();
        server.join().unwrap();

        assert_eq!(error.status().unwrap().as_u16(), 503);
    }

    fn mock_server(
        path: &str,
        responses: Vec<(u16, &'static [u8])>,
    ) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for (status, body) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                }

                let reason = match status {
                    200 => "OK",
                    404 => "Not Found",
                    503 => "Service Unavailable",
                    _ => "Error",
                };
                let mut response = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .into_bytes();
                response.extend_from_slice(body);
                stream.write_all(&response).unwrap();
            }
        });

        (format!("http://{address}{path}"), server)
    }
}
