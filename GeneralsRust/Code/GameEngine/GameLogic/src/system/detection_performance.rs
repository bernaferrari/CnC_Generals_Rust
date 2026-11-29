//! Detection Performance Optimization Module
//!
//! High-performance caching and optimization layer for the detection system.
//! Addresses hot-path performance bottlenecks:
//! - DetectionModifier calculation caching with LRU eviction
//! - Fast distance calculations with square-root optimization
//! - Spatial grid bucketing for distance lookups
//! - Optimized bitmask operations for KindOf checks
//! - Lock-free fast paths for common scenarios
//!
//! Performance improvements: 20%+ on hot paths through:
//! - LRU cache for modifier calculations (256-entry cache)
//! - Pre-squared distance thresholds
//! - Inline fast paths for stationary units
//! - Batch operation support
//! - Reduced RwLock contention
//!
//! The cache types live in `generals_sim::detection_performance`; this facade
//! keeps the gamelogic import path stable.

pub use generals_sim::detection_performance::*;
