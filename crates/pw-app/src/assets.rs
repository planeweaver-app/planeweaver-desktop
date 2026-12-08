//! The pixels the renderer asks for: the map and the token images.

use crate::*;
use std::sync::Arc;

use pw_core::map::AssetRef;
use pw_render::gpu::{AssetImage, AssetSource};

impl App {
    /// The assets the renderer asks for.
    ///
    /// The token images are looked for beside the map, because that is
    /// where a DM's files are: the map and its tokens travel together.
    ///
    /// Public because the GPUI shell draws the same document with the same
    /// renderer: it must hand the renderer the same map and token files, not
    /// a second reading of them.
    pub fn assets(&self) -> Assets {
        Assets {
            map: Some(Arc::clone(&self.map)),
            tokens: std::collections::HashMap::new(),
            directory: self.map_directory.clone(),
        }
    }
}

/// The assets the renderer asks for.
pub struct Assets {
    /// The map, shared with the application: the renderer asks for its
    /// pixels once and caches the texture, so the twelve megabytes are
    /// cloned only when the upload actually happens, never per frame.
    map: Option<Arc<AssetImage>>,
    /// The token images, by asset name, loaded from disk when they are
    /// first asked for.
    ///
    /// A token's image is a file beside the map, so it is read once and
    /// kept: the renderer asks for the pixels of every texture it draws,
    /// and reading a file every frame would be absurd.
    tokens: std::collections::HashMap<String, AssetImage>,
    /// Where the token images are looked for.
    directory: Option<std::path::PathBuf>,
}

impl AssetSource for Assets {
    fn pixels(&mut self, asset: &AssetRef) -> Option<AssetImage> {
        if crate::document::is_map_asset(asset.as_str()) {
            return self.map.as_deref().cloned();
        }
        // A token's image, read from beside the map.
        if let Some(cached) = self.tokens.get(asset.as_str()) {
            return Some(cached.clone());
        }
        let directory = self.directory.as_ref()?;
        // The gallery lists the map's `tokens/` directory, but a token's
        // image can also have been named by `--token` from anywhere and
        // copied next to the map. Look where the gallery looks first, then
        // beside the map.
        let tokens = directory.join("tokens").join(asset.as_str());
        let direct = directory.join(asset.as_str());
        let path = if tokens.is_file() { tokens } else { direct };
        let Ok(image) = image::open(&path) else {
            return None;
        };
        let rgba = image.to_rgba8();
        let (width, height) = rgba.dimensions();
        let mut bytes = Vec::with_capacity((width * height * 4) as usize);
        for pixel in rgba.pixels() {
            bytes.extend_from_slice(&pixel.0);
        }
        let asset_image = AssetImage {
            width,
            height,
            rgba: bytes,
        };
        self.tokens
            .insert(asset.as_str().to_string(), asset_image.clone());
        Some(asset_image)
    }
}
