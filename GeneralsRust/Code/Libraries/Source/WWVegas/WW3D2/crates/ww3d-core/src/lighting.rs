use crate::RenderObjClassId;
/// Lighting system for WW3D
///
/// This module implements dynamic lights and light environments.
use crate::material::Color;
use crate::render_object::{RenderInfo, RenderObject};
use crate::w3d_format::*;
use glam::{Mat4, Vec3};
use std::any::Any;
use std::fmt::Debug;

/// Light types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightType {
    /// Directional light (like the sun)
    Directional,
    /// Point light (omnidirectional)
    Point,
    /// Spot light (cone-shaped)
    Spot,
}

/// Attenuation parameters for point and spot lights
#[derive(Debug, Clone, Copy)]
pub struct Attenuation {
    pub constant: f32,
    pub linear: f32,
    pub quadratic: f32,
}

impl Attenuation {
    pub fn new(constant: f32, linear: f32, quadratic: f32) -> Self {
        Self {
            constant,
            linear,
            quadratic,
        }
    }

    pub fn none() -> Self {
        Self {
            constant: 1.0,
            linear: 0.0,
            quadratic: 0.0,
        }
    }

    pub fn calculate(&self, distance: f32) -> f32 {
        1.0 / (self.constant + self.linear * distance + self.quadratic * distance * distance)
    }
}

impl Default for Attenuation {
    fn default() -> Self {
        Self::none()
    }
}

/// Light parameters
#[derive(Debug, Clone)]
pub struct Light {
    name: String,
    light_type: LightType,
    position: Vec3,
    direction: Vec3,
    color: Color,
    intensity: f32,
    range: f32,
    attenuation: Attenuation,
    spot_inner_angle: f32,
    spot_outer_angle: f32,
    cast_shadows: bool,
    enabled: bool,
}

impl Light {
    pub fn new(name: String, light_type: LightType) -> Self {
        Self {
            name,
            light_type,
            position: Vec3::ZERO,
            direction: Vec3::NEG_Y,
            color: Color::WHITE,
            intensity: 1.0,
            range: 100.0,
            attenuation: Attenuation::default(),
            spot_inner_angle: 30.0_f32.to_radians(),
            spot_outer_angle: 45.0_f32.to_radians(),
            cast_shadows: false,
            enabled: true,
        }
    }

    pub fn directional(name: String, direction: Vec3, color: Color, intensity: f32) -> Self {
        let mut light = Self::new(name, LightType::Directional);
        light.direction = direction.normalize();
        light.color = color;
        light.intensity = intensity;
        light
    }

    pub fn point(name: String, position: Vec3, color: Color, intensity: f32, range: f32) -> Self {
        let mut light = Self::new(name, LightType::Point);
        light.position = position;
        light.color = color;
        light.intensity = intensity;
        light.range = range;
        light.attenuation = Attenuation::new(1.0, 0.09, 0.032);
        light
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spot(
        name: String,
        position: Vec3,
        direction: Vec3,
        color: Color,
        intensity: f32,
        range: f32,
        inner_angle: f32,
        outer_angle: f32,
    ) -> Self {
        let mut light = Self::new(name, LightType::Spot);
        light.position = position;
        light.direction = direction.normalize();
        light.color = color;
        light.intensity = intensity;
        light.range = range;
        light.spot_inner_angle = inner_angle;
        light.spot_outer_angle = outer_angle;
        light.attenuation = Attenuation::new(1.0, 0.09, 0.032);
        light
    }

    pub fn from_w3d(w3d_light: &W3dLightStruct) -> Self {
        // Extract light type from attributes
        let light_type = match w3d_light.attributes & 0x3 {
            1 => LightType::Point,
            2 => LightType::Spot,
            _ => LightType::Directional,
        };

        let mut light = Self::new("Light".to_string(), light_type);

        // Convert diffuse color to Color (convert u8 to f32)
        let diffuse = &w3d_light.diffuse;
        light.color = Color::new(
            diffuse.r as f32 / 255.0,
            diffuse.g as f32 / 255.0,
            diffuse.b as f32 / 255.0,
            diffuse.a as f32 / 255.0,
        );
        light.intensity = w3d_light.intensity;

        light
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_name(&mut self, name: String) {
        self.name = name;
    }

    pub fn light_type(&self) -> LightType {
        self.light_type
    }

    pub fn position(&self) -> Vec3 {
        self.position
    }

    pub fn set_position(&mut self, position: Vec3) {
        self.position = position;
    }

    pub fn direction(&self) -> Vec3 {
        self.direction
    }

    pub fn set_direction(&mut self, direction: Vec3) {
        self.direction = direction.normalize();
    }

    pub fn color(&self) -> Color {
        self.color
    }

    pub fn set_color(&mut self, color: Color) {
        self.color = color;
    }

    pub fn intensity(&self) -> f32 {
        self.intensity
    }

    pub fn set_intensity(&mut self, intensity: f32) {
        self.intensity = intensity;
    }

    pub fn range(&self) -> f32 {
        self.range
    }

    pub fn set_range(&mut self, range: f32) {
        self.range = range;
    }

    pub fn attenuation(&self) -> &Attenuation {
        &self.attenuation
    }

    pub fn set_attenuation(&mut self, attenuation: Attenuation) {
        self.attenuation = attenuation;
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn cast_shadows(&self) -> bool {
        self.cast_shadows
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_light_creation() {
        let light = Light::directional("sun".to_string(), Vec3::NEG_Y, Color::WHITE, 1.0);

        assert_eq!(light.name(), "sun");
        assert_eq!(light.light_type(), LightType::Directional);
        assert!(light.is_enabled());
    }

    #[test]
    fn test_point_light() {
        let light = Light::point(
            "bulb".to_string(),
            Vec3::new(0.0, 5.0, 0.0),
            Color::WHITE,
            1.0,
            10.0,
        );

        assert_eq!(light.light_type(), LightType::Point);
        assert_eq!(light.range(), 10.0);
    }

    #[test]
    fn test_spot_light() {
        let light = Light::spot(
            "spot".to_string(),
            Vec3::ZERO,
            Vec3::NEG_Y,
            Color::WHITE,
            1.0,
            20.0,
            30.0_f32.to_radians(),
            45.0_f32.to_radians(),
        );

        assert_eq!(light.light_type(), LightType::Spot);
    }

    #[test]
    fn test_attenuation() {
        let attenuation = Attenuation::new(1.0, 0.09, 0.032);

        let factor_near = attenuation.calculate(1.0);
        let factor_far = attenuation.calculate(10.0);

        assert!(factor_near > factor_far);
    }

}
