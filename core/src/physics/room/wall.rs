//! What a wall, floor or ceiling holds back and stores, from its layers.

use crate::model::construction::Layer;

use super::{INDOOR_RESISTANCE, OUTDOOR_RESISTANCE};

/// A layer of concrete of 0.2 m gets this many stores. Others get as many as
/// they need for the same precision, as in the Modelica Buildings Library.
const STORES_IN_REFERENCE_LAYER: f64 = 3.0;
/// Resistance times heat stored of 0.2 m of concrete, in s.
const REFERENCE_LAYER: f64 = (0.2 / 1.4) * (0.2 * 2240.0 * 840.0);

/// One m² of a wall, as a row of stores with resistances between them.
#[derive(Clone, Debug)]
pub struct Wall {
    /// From the room outwards.
    pub stores: Vec<Store>,
    /// From the last store to the outdoor air in m²·K/W. `None` if no heat
    /// passes there.
    pub to_outdoors: Option<f64>,
    /// From the last store to the end of the part of the wall that belongs to this
    /// room, in m²·K/W. The part of the next room begins there. `None` in a wall to the
    /// outdoors, which belongs to one room.
    pub to_next_part: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
pub struct Store {
    /// From the store before, or from the surface, in m²·K/W.
    pub resistance: f64,
    /// Heat stored, in J/(m²·K).
    pub capacity: f64,
}

impl Wall {
    pub fn to_outdoors(layers: &[Layer]) -> Self {
        let slabs = layers.iter().map(Slab::of);
        let (stores, rest) = stores(slabs);
        Self {
            stores,
            to_outdoors: Some(rest + OUTDOOR_RESISTANCE),
            to_next_part: None,
        }
    }

    /// To a space inside the building that is not simulated.
    pub fn to_space(layers: &[Layer]) -> Self {
        let mut wall = Self::to_outdoors(layers);
        let more = INDOOR_RESISTANCE - OUTDOOR_RESISTANCE;
        wall.to_outdoors = wall.to_outdoors.map(|it| it + more);
        wall
    }

    /// The part of an inner wall that belongs to this room.
    ///
    /// With the same temperature on both sides, heat enters the wall from both and
    /// never passes through, so somewhere inside is a plane that no heat crosses.
    /// This room warms the wall up to there, and the neighbour the rest. In a wall
    /// that is the same from both sides, the plane is in the middle.
    ///
    /// The wall between two rooms of the building is shared at the same plane. Heat
    /// crosses it when one of them is warmer: see [`super::Passage`].
    pub fn to_next_room(layers: &[Layer]) -> Self {
        let slabs: Vec<_> = layers.iter().map(Slab::of).collect();
        // When the temperature changes slowly, the heat for each place in the
        // wall comes from both sides, and more from the nearer one: in inverse
        // proportion to the resistance on the way.
        let total: f64 = slabs.iter().map(|it| it.resistance).sum();
        let mut before = 0.0;
        let mut own_capacity = 0.0;
        for slab in &slabs {
            let middle = before + slab.resistance / 2.0;
            own_capacity += slab.capacity * (1.0 - middle / total);
            before += slab.resistance;
        }

        let own_slabs = slabs.into_iter().map_while(|slab| {
            let share = (own_capacity / slab.capacity).min(1.0);
            own_capacity -= share * slab.capacity;
            (share > 0.0).then(|| slab.part(share))
        });
        let (stores, rest) = stores(own_slabs);
        Self {
            stores,
            to_outdoors: None,
            to_next_part: Some(rest),
        }
    }
}

/// One m² of one layer.
#[derive(Clone, Copy)]
struct Slab {
    resistance: f64,
    capacity: f64,
}

impl Slab {
    fn of(layer: &Layer) -> Self {
        Self {
            resistance: layer.thickness_m / layer.conductivity_w_mk,
            capacity: layer.thickness_m * layer.density_kg_m3 * layer.heat_capacity_j_kgk,
        }
    }

    fn part(self, share: f64) -> Self {
        Self {
            resistance: self.resistance * share,
            capacity: self.capacity * share,
        }
    }
}

/// The stores of `slabs`, each in the middle of its piece, and the resistance
/// that is left behind the last one.
fn stores(slabs: impl Iterator<Item = Slab>) -> (Vec<Store>, f64) {
    let mut stores = Vec::new();
    let mut rest = 0.0;
    for slab in slabs {
        // How deep heat gets in a given time goes with the root of R times C.
        let depth = (slab.resistance * slab.capacity / REFERENCE_LAYER).sqrt();
        let count = (STORES_IN_REFERENCE_LAYER * depth).ceil().max(1.0);
        let piece = slab.part(1.0 / count);
        for _ in 0..count as usize {
            stores.push(Store {
                resistance: rest + piece.resistance / 2.0,
                capacity: piece.capacity,
            });
            rest = piece.resistance / 2.0;
        }
    }
    (stores, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(thickness_m: f64, conductivity_w_mk: f64, density_kg_m3: f64) -> Layer {
        Layer {
            material: "Test".to_owned(),
            thickness_m,
            conductivity_w_mk,
            density_kg_m3,
            heat_capacity_j_kgk: 1000.0,
            source: None,
        }
    }

    fn capacity(wall: &Wall) -> f64 {
        wall.stores.iter().map(|it| it.capacity).sum()
    }

    /// From the surface to the part of the next room.
    fn resistance(wall: &Wall) -> f64 {
        let stores: f64 = wall.stores.iter().map(|it| it.resistance).sum();
        stores + wall.to_next_part.expect("an inner wall")
    }

    fn assert_close(one: f64, two: f64) {
        assert!((one - two).abs() < 1e-9 * two, "{one} is not {two}");
    }

    #[test]
    fn a_wall_that_is_the_same_from_both_sides_is_shared_in_the_middle() {
        let board = layer(0.01, 0.2, 800.0);
        let wall = Wall::to_next_room(&[board.clone(), layer(0.1, 0.04, 50.0), board]);
        assert_eq!(wall.stores.len(), 2);
        assert_close(capacity(&wall), 8000.0 + 2500.0);
        // Half the board, and then the other half with a quarter of the insulation.
        assert_close(wall.stores[0].resistance, 0.025);
        assert_close(wall.stores[1].resistance, 0.025 + 0.625);
        assert_eq!(wall.to_outdoors, None);
    }

    #[test]
    fn the_rooms_on_both_sides_share_the_whole_wall() {
        let mut layers = vec![
            layer(0.02, 0.1, 500.0),
            layer(0.03, 0.04, 40.0),
            layer(0.2, 1.4, 2300.0),
        ];
        let whole: f64 = layers.iter().map(|it| Slab::of(it).resistance).sum();
        let here = Wall::to_next_room(&layers);
        layers.reverse();
        let there = Wall::to_next_room(&layers);
        assert_close(resistance(&here) + resistance(&there), whole);
        let (here, there) = (capacity(&here), capacity(&there));
        assert_close(here + there, 10_000.0 + 1200.0 + 460_000.0);
        assert!(
            here < there,
            "the insulation keeps the concrete from this room"
        );
    }

    #[test]
    fn a_wall_to_the_outdoors_keeps_its_resistance_and_all_its_heat() {
        let wall = Wall::to_outdoors(&[layer(0.1, 0.04, 40.0), layer(0.4, 1.4, 2300.0)]);
        let before: f64 = wall.stores.iter().map(|it| it.resistance).sum();
        let after = wall.to_outdoors.expect("heat passes");
        assert_close(before + after, 2.5 + 0.4 / 1.4 + 0.04);
        assert_close(capacity(&wall), 4000.0 + 920_000.0);
        assert!(wall.stores.len() > 6, "thick concrete has several stores");
    }
}
