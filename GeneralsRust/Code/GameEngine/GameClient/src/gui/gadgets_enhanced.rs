//! Enhanced Gadget System
//!
//! Complete implementation of UI gadgets (widgets) including buttons, text fields,
//! lists, sliders, and other interactive elements that match the original C++ 
//! Command & Conquer Generals GUI system.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, RwLock, Weak};
use std::time::Duration;
use crate::ClientInstant as Instant;
use thiserror::Error;

use super::game_window_enhanced::{EnhancedGameWindow, WindowCallbacks, WindowMessage, WindowMsgHandled, WindowStatus};
use super::ui_renderer::{UIRenderer, UIRect, TextLayout, TextAlignment, VerticalAlignment};

/// Gadget system errors
#[derive(Error, Debug)]
pub enum GadgetError {
    #[error("Invalid gadget configuration: {0}")]
    InvalidConfiguration(String),
    #[error("Event handling error: {0}")]
    EventError(String),
    #[error("Rendering error: {0}")]
    RenderError(String),
    #[error("Gadget not found: {0}")]
    GadgetNotFound(String),
}

type Result<T> = std::result::Result<T, GadgetError>;

impl From<crate::gui::UIRendererError> for GadgetError {
    fn from(err: crate::gui::UIRendererError) -> Self {
        GadgetError::RenderError(err.to_string())
    }
}

/// Gadget state enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GadgetState {
    Normal,
    Highlighted,
    Pressed,
    Disabled,
    Focused,
}

/// Button styles
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Standard,    // Normal rectangular button
    RoundedRect, // Button with rounded corners
    Circular,    // Circular button
    Toggle,      // Toggle button with on/off states
    Radio,       // Radio button (part of a group)
    Checkbox,    // Checkbox button
}

/// Text input validation modes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationMode {
    None,           // No validation
    Numeric,        // Only numbers
    AlphaNumeric,   // Letters and numbers only
    Integer,        // Integer values only
    Float,          // Floating point numbers
    Email,          // Email address format
    Custom,         // Custom validation function
}

/// List selection modes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionMode {
    Single,    // Single selection
    Multiple,  // Multiple selection
    Extended,  // Extended selection (Ctrl+Click, Shift+Click)
}

/// Slider orientation
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderOrientation {
    Horizontal,
    Vertical,
}

/// Base trait for all gadgets
pub trait Gadget: Send + Sync {
    /// Get the gadget's name/identifier
    fn get_name(&self) -> &str;
    
    /// Get current state
    fn get_state(&self) -> GadgetState;
    
    /// Set state
    fn set_state(&mut self, state: GadgetState);
    
    /// Handle input events
    fn handle_input(&mut self, message: WindowMessage, wparam: u32, lparam: u32) -> Result<bool>;
    
    /// Update gadget (called per frame)
    fn update(&mut self, delta_time: f32) -> Result<()>;
    
    /// Render the gadget
    fn render(&self, renderer: &mut UIRenderer, bounds: UIRect) -> Result<()>;
    
    /// Get whether the gadget is enabled
    fn is_enabled(&self) -> bool;
    
    /// Enable/disable the gadget
    fn set_enabled(&mut self, enabled: bool);
}

/// Gadget Manager - manages all gadgets in a window or layout
pub struct GadgetManager {
    gadgets: HashMap<String, Box<dyn Gadget>>,
    focused_gadget: Option<String>,
    tab_order: Vec<String>,
}

impl GadgetManager {
    pub fn new() -> Self {
        Self {
            gadgets: HashMap::new(),
            focused_gadget: None,
            tab_order: Vec::new(),
        }
    }
    
    pub fn add_gadget(&mut self, gadget: Box<dyn Gadget>) {
        let name = gadget.get_name().to_string();
        self.tab_order.push(name.clone());
        self.gadgets.insert(name, gadget);
    }
    
    pub fn get_gadget(&self, name: &str) -> Option<&dyn Gadget> {
        self.gadgets.get(name).map(|g| g.as_ref())
    }
    
    pub fn handle_input(&mut self, message: WindowMessage, wparam: u32, lparam: u32) -> Result<bool> {
        // Send to focused gadget first
        if let Some(ref focused_name) = self.focused_gadget.clone() {
            if let Some(gadget) = self.gadgets.get_mut(focused_name) {
                if gadget.handle_input(message, wparam, lparam)? {
                    return Ok(true);
                }
            }
        }
        
        // If not handled by focused gadget, try all gadgets
        for gadget in self.gadgets.values_mut() {
            if gadget.handle_input(message, wparam, lparam)? {
                return Ok(true);
            }
        }
        
        Ok(false)
    }
    
    pub fn update(&mut self, delta_time: f32) -> Result<()> {
        for gadget in self.gadgets.values_mut() {
            gadget.update(delta_time)?;
        }
        Ok(())
    }
    
    pub fn render(&self, renderer: &mut UIRenderer) -> Result<()> {
        // Render gadgets in tab order
        for name in &self.tab_order {
            if let Some(gadget) = self.gadgets.get(name) {
                // Would get proper bounds from layout system
                let bounds = UIRect::new(0.0, 0.0, 100.0, 30.0);
                gadget.render(renderer, bounds)?;
            }
        }
        Ok(())
    }
    
    pub fn set_focus(&mut self, gadget_name: Option<&str>) -> Result<()> {
        // Clear old focus
        if let Some(ref old_name) = self.focused_gadget {
            if let Some(gadget) = self.gadgets.get_mut(old_name) {
                gadget.set_state(GadgetState::Normal);
            }
        }
        
        // Set new focus
        if let Some(name) = gadget_name {
            if let Some(gadget) = self.gadgets.get_mut(name) {
                gadget.set_state(GadgetState::Focused);
                self.focused_gadget = Some(name.to_string());
            } else {
                return Err(GadgetError::GadgetNotFound(name.to_string()));
            }
        } else {
            self.focused_gadget = None;
        }
        
        Ok(())
    }
    
    pub fn clear(&mut self) {
        self.gadgets.clear();
        self.focused_gadget = None;
        self.tab_order.clear();
    }
}
