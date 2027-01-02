//! Legacy actors are Z-up. The shared simulation owns the Y-up flight,
//! ignition, fuel, target loss and delayed missile retirement rules.

#[cfg(test)]
mod tests;

// Sample this world's terrain at map spacing. Bound the walk by the grid
// dimensions even when the target lies outside the map.
