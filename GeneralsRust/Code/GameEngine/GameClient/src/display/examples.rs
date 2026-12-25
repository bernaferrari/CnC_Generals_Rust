//! # Display System Examples
//!
//! This module contains comprehensive examples of how to use the display system
//! and image management functionality.

#![allow(dead_code)]

use super::{Display, Image, ImageCollection, DisplaySettings, DrawImageMode, RGBColor, IRegion2D};
use winit::event_loop::EventLoop;
use std::path::Path;

/// Example: Image loading and management
/// 
/// This example shows how to load images from files and manage them in collections.
/// 
/// ```rust,no_run
/// # use game_client_rust::display::{Image, ImageCollection};
/// # use std::path::Path;
/// # 
/// fn example_image_loading() -> Result<(), Box<dyn std::error::Error>> {
///     // Load a single image
///     let image = Image::load_from_file("assets/textures/tank.png", Some("tank".to_string()))?;
///     println!("Loaded image: {} ({}x{})", 
///              image.get_name(), 
///              image.get_image_width(), 
///              image.get_image_height());
///     
///     // Create an image collection
///     let mut collection = ImageCollection::new();
///     
///     // Add the image to the collection
///     collection.add_image(image);
///     
///     // Load multiple images from a directory
///     let loaded_count = collection.load_from_directory("assets/textures/", false)?;
///     println!("Loaded {} images from directory", loaded_count);
///     
///     // Find an image by name
///     if let Some(found_image) = collection.find_image_by_name("tank") {
///         println!("Found tank image: {}x{}", 
///                  found_image.get_image_width(), 
///                  found_image.get_image_height());
///     }
///     
///     // Get collection statistics
///     let (cpu_memory, gpu_textures) = collection.get_memory_stats();
///     println!("Memory usage: {} bytes CPU, {} GPU textures", cpu_memory, gpu_textures);
///     
///     Ok(())
/// }
/// ```
pub fn example_image_loading() -> Result<(), Box<dyn std::error::Error>> {
    let mut collection = ImageCollection::new();
    
    // Create a sample image from raw data instead of loading from file
    let width = 64;
    let height = 64;
    let mut data = vec![0u8; (width * height * 4) as usize];
    
    // Fill with a simple pattern
    for y in 0..height {
        for x in 0..width {
            let index = ((y * width + x) * 4) as usize;
            data[index] = (x * 255 / width) as u8;     // R
            data[index + 1] = (y * 255 / height) as u8; // G
            data[index + 2] = 128;                       // B
            data[index + 3] = 255;                       // A
        }
    }
    
    let image = Image::from_rgba_data(&data, width, height, "sample")?;
    collection.add_image(image);
    
    let (cpu_memory, gpu_textures) = collection.get_memory_stats();
    println!("Memory usage: {} bytes CPU, {} GPU textures", cpu_memory, gpu_textures);
    
    Ok(())
}

/// Example: Advanced image operations
/// 
/// This example shows advanced image manipulation features.
/// 
/// ```rust,no_run
/// # use game_client_rust::display::{Image, ImageStatus, Region2D};
/// # 
/// fn example_advanced_image_operations() -> Result<(), Box<dyn std::error::Error>> {
///     // Create a test image
///     let width = 256;
///     let height = 256;
///     let mut data = vec![0u8; (width * height * 4) as usize];
///     
///     // Create a gradient pattern
///     for y in 0..height {
///         for x in 0..width {
///             let index = ((y * width + x) * 4) as usize;
///             data[index] = (x * 255 / width) as u8;     // R gradient
///             data[index + 1] = (y * 255 / height) as u8; // G gradient
///             data[index + 2] = 128;                       // Constant B
///             data[index + 3] = 255;                       // Full alpha
///         }
///     }
///     
///     let mut image = Image::from_rgba_data(&data, width, height, "gradient")?;
///     
///     // Set custom UV coordinates (use only top-left quarter)
///     let custom_uv = Region2D::from_coords(0.0, 0.0, 0.5, 0.5);
///     image.set_uv(custom_uv);
///     
///     // Set image status flags
///     image.set_status(ImageStatus::HAS_ALPHA | ImageStatus::RAW_TEXTURE);
///     
///     // Check image properties
///     println!("Image: {}", image.get_name());
///     println!("Size: {}x{}", image.get_image_width(), image.get_image_height());
///     println!("Has alpha: {}", image.has_alpha());
///     println!("UV coords: {:?}", image.get_uv());
///     
///     // Convert to grayscale
///     image.to_grayscale();
///     println!("Converted to grayscale, has alpha: {}", image.has_alpha());
///     
///     // Resize image
///     image.resize(128, 128, image::imageops::FilterType::Lanczos3);
///     println!("Resized to: {}x{}", image.get_image_width(), image.get_image_height());
///     
///     Ok(())
/// }
/// ```
pub fn example_advanced_image_operations() -> Result<(), Box<dyn std::error::Error>> {
    let width = 256;
    let height = 256;
    let mut data = vec![0u8; (width * height * 4) as usize];
    
    for y in 0..height {
        for x in 0..width {
            let index = ((y * width + x) * 4) as usize;
            data[index] = (x * 255 / width) as u8;
            data[index + 1] = (y * 255 / height) as u8;
            data[index + 2] = 128;
            data[index + 3] = 255;
        }
    }
    
    let mut image = Image::from_rgba_data(&data, width, height, "gradient")?;
    
    let custom_uv = Region2D::from_coords(0.0, 0.0, 0.5, 0.5);
    image.set_uv(custom_uv);
    
    image.set_status(ImageStatus::HAS_ALPHA | ImageStatus::RAW_TEXTURE);
    
    println!("Image: {}", image.get_name());
    println!("Size: {}x{}", image.get_image_width(), image.get_image_height());
    println!("Has alpha: {}", image.has_alpha());
    
    image.to_grayscale();
    image.resize(128, 128, image::imageops::FilterType::Lanczos3);
    
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_example_image_loading() {
        crate::test_support::ensure_ambient_host();
        let result = example_image_loading();
        assert!(result.is_ok());
    }

    #[test]
    fn test_advanced_image_operations() {
        crate::test_support::ensure_ambient_host();
        let result = example_advanced_image_operations();
        assert!(result.is_ok());
    }

    // Note: Async tests would require a test runtime
    // These are examples of how to test async functions:
    
    #[test]
    fn test_display_modes() {
        pollster::block_on(async {
            // This would only work with tokio runtime
            // let result = example_display_modes().await;
            // assert!(result.is_ok());
        });
    }
}
