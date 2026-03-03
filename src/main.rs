use gtk::prelude::*;
use gtk::{Application, ApplicationWindow, Picture, EventControllerKey, Box, CssProvider};
use gtk::gdk_pixbuf::Pixbuf;
use glib::Propagation;
use reqwest;
use scraper::{Html, Selector};
use tokio::runtime::Runtime;
use std::boxed::Box as StdBox;

const APP_ID: &str = "com.xkcd.viewer";

fn main() -> Result<(), StdBox<dyn std::error::Error>> {
    // Initialize a multi-threaded Tokio runtime
    let rt = Runtime::new()?;
    let _guard = rt.enter();

    // Spawn the runtime on a background thread
    std::thread::spawn(move || {
        rt.block_on(async {
            // Keep the runtime alive
            futures::future::pending::<()>().await
        })
    });

    let app = Application::new(Some(APP_ID), Default::default());
    
    app.connect_activate(|app| {
        build_ui(app);
    });
    
    let args: Vec<String> = std::env::args().collect();
    app.run_with_args(&args);
    Ok(())
}

fn build_ui(app: &Application) {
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
    window.style_context().add_provider(&css_provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);

    let picture = Picture::new();
    picture.set_can_shrink(true);
    picture.set_hexpand(true);
    picture.set_vexpand(true);

    // Create a box with 20px margin around the picture
    let padding_box = Box::new(gtk::Orientation::Vertical, 0);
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

    // Clone for use in async block
    let picture_clone = picture.clone();
    let window_clone = window.clone();

    glib::spawn_future_local(async move {
        match fetch_latest_xkcd().await {
            Ok(img_data) => {
                // Save image data to temporary file to avoid lifetime issues
                let temp_path = std::env::temp_dir().join(format!(
                    "xkcd_{}.png",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_nanos()
                ));

                if std::fs::write(&temp_path, &img_data).is_ok() {
                    // Load the pixbuf in the main thread
                    let path_clone = temp_path.clone();
                    let picture_ref = picture_clone.clone();
                    let window_ref = window_clone.clone();

                    glib::idle_add_local(move || {
                        if let Ok(pixbuf) = Pixbuf::from_file(&path_clone) {
                            // Set window size to match image dimensions plus padding (20px on each side = 40px total)
                            let width = pixbuf.width() + 40;
                            let height = pixbuf.height() + 40;

                            picture_ref.set_pixbuf(Some(&pixbuf));

                            // Set the window size BEFORE presenting it
                            window_ref.set_default_size(width, height);

                            // Now present the window with the correct size
                            window_ref.present();
                        }
                        // Clean up temp file
                        let _ = std::fs::remove_file(&path_clone);
                        glib::ControlFlow::Break
                    });
                }
            }
            Err(e) => {
                eprintln!("Error fetching comic: {}", e);
            }
        }
    });
}

async fn fetch_latest_xkcd() -> Result<Vec<u8>, StdBox<dyn std::error::Error>> {
    let client = reqwest::Client::new();
    let resp = client.get("https://xkcd.com/").send().await?;
    let body = resp.text().await?;
    let document = Html::parse_document(&body);

    let img_selector = Selector::parse(r#"div#comic img"#).unwrap();
    let img_src = document
        .select(&img_selector)
        .next()
        .ok_or("Comic image not found")?
        .value()
        .attr("src")
        .ok_or("Image source not found")?;

    let img_url = if img_src.starts_with("//") {
        format!("https:{}", img_src)
    } else if img_src.starts_with("/") {
        format!("https://xkcd.com{}", img_src)
    } else {
        img_src.to_string()
    };

    // Try high-res URL first
    let hi_res_url = img_url.replace(".png", "_2x.png");

    // Attempt high-res first, fallback to original
    match client.get(&hi_res_url).send().await {
        Ok(resp) => {
            if resp.status().is_success() {
                Ok(resp.bytes().await?.to_vec())
            } else {
                let resp = client.get(&img_url).send().await?;
                Ok(resp.bytes().await?.to_vec())
            }
        },
        Err(_) => {
            let resp = client.get(&img_url).send().await?;
            Ok(resp.bytes().await?.to_vec())
        }
    }
}




