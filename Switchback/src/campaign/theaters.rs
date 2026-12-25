//! Grid coordinates are the road's survey stakes. Round the corners before
//! handing the exact same polyline to both the renderer and the simulation.
use super::{Mission, convoys::Attack, convoys::Attack::*};
type Point = (i8, i8);

struct Plan {
    name: &'static str,
    brief: &'static str,
    cash: u32,
    roads: &'static [&'static [Point]],
    pads: &'static [Point],
    orders: &'static [Attack],
}

pub(super) fn missions() -> impl Iterator<Item = Mission> {
    PLANS.iter().enumerate().map(|(i, plan)| {
        // Mission 0, Copper Bend, has a bespoke tutorial timetable.
        let id = i + 1;
        Mission {
            id,
            biome: id / 6,
            name: plan.name.into(),
            brief: plan.brief.into(),
            cash: plan.cash,
            roads: plan.roads.iter().map(|r| survey(r)).collect(),
            pads: plan.pads.iter().map(|&p| point(p)).collect(),
            waves: plan
                .orders
                .iter()
                .enumerate()
                .map(|(i, attack)| attack.wave(id, plan.roads.len(), i, plan.orders.len()))
                .collect(),
        }
    })
}

fn point((x, z): Point) -> [f32; 2] {
    [f32::from(x).max(1.5), f32::from(z)]
}

fn survey(stakes: &[Point]) -> Vec<[f32; 2]> {
    let mut road = vec![point(stakes[0])];
    for turn in stakes.windows(3) {
        let [x, z] = point(turn[1]);
        let approach = |other| {
            let [a, b] = point(other);
            let scale = (1.8 / (a - x).hypot(b - z)).min(0.42);
            [(a - x) * scale, (b - z) * scale]
        };
        let [ax, az] = approach(turn[0]);
        let [bx, bz] = approach(turn[2]);
        // Quadratic Bézier through the turn. Four short segments also
        // keep heading changes gradual for wheeled vehicles.
        for step in 0..=4 {
            let t = step as f32 * 0.25;
            let s = 1. - t;
            road.push([x + ax * s * s + bx * t * t, z + az * s * s + bz * t * t]);
        }
    }
    road.push(point(stakes[stakes.len() - 1]));
    road
}

// Keep roads on adjacent lines so shared stretches can be edited together.
#[rustfmt::skip]
const PLANS: &[Plan] = &[
    // Amber Wells
    Plan {
        name: "Scissor Pass",
        brief: "Both trails meet at the wells. Cover the junction before the scouts split up.",
        cash: 360,
        roads: &[
            &[(1,4),(9,4),(13,9),(20,9),(24,13),(30,13)],
            &[(1,14),(9,14),(13,9),(20,9),(24,13),(30,13)],
        ],
        pads: &[(5,6),(9,7),(5,12),(9,11),(14,6),(15,11),(19,7),(19,12),(24,10),(26,15)],
        orders: &[Patrol,Fork,Tanks,Sprint,Feint,Ambush,Anvil],
    },
    Plan {
        name: "Saffron Mile",
        brief: "The shield trucks travel in tight columns around the salt flats.",
        cash: 350,
        roads: &[
            &[(1,6),(5,6),(5,14),(14,14),(14,4),(25,4),(25,12),(30,12)],
        ],
        pads: &[(3,10),(8,7),(8,12),(12,10),(11,5),(17,6),(21,2),(23,8),(17,12),(26,15),(28,5)],
        orders: &[Pack,Chase,Shield,Sprint,Tanks,Shield,Ambush,Wedge],
    },
    Plan {
        name: "The Eye",
        brief: "A repair crew has joined the column. Catch it before it can circle the reservoir.",
        cash: 400,
        roads: &[
            &[(1,9),(7,9),(10,4),(21,4),(24,9),(30,9)],
            &[(1,9),(7,9),(10,14),(21,14),(24,9),(30,9)],
        ],
        pads: &[(5,6),(5,12),(11,7),(11,11),(15,2),(16,12),(19,6),(21,10),(24,5),(24,13),(27,7)],
        orders: &[Fork,Feint,Repairs,Chase,Screen,Sprint,Wedge,Escort],
    },
    Plan {
        name: "Mirage Post",
        brief: "Two patrols trade places at the crossroads. Watch for a dash through the south gate.",
        cash: 420,
        roads: &[
            &[(1,4),(7,4),(18,14),(23,14),(27,9),(30,9)],
            &[(1,14),(7,14),(18,4),(23,4),(27,9),(30,9)],
        ],
        pads: &[(5,6),(5,12),(9,9),(12,5),(13,13),(16,9),(20,6),(20,12),(24,9),(27,5),(27,13)],
        orders: &[Sprint,Pack,Fork,Repairs,Chase,Screen,Feint,Hospital,Anvil],
    },
    Plan {
        name: "Last Oasis",
        brief: "Keep the distress signal on air. A siege engine is closing on the final relay.",
        cash: 430,
        roads: &[
            &[(1,12),(7,12),(7,4),(16,4),(16,12),(23,12),(23,6),(30,6)],
            &[(1,12),(7,12),(11,15),(19,15),(23,12),(23,6),(30,6)],
        ],
        pads: &[(4,9),(4,15),(9,6),(10,11),(13,7),(14,13),(18,5),(18,10),(21,8),(23,15),(26,10),(26,4)],
        orders: &[Patrol,Wedge,Feint,Escort,Ambush,Screen,Anvil,Sprint,Hospital,Siege],
    },
    // Timberline
    Plan {
        name: "Needle Ridge",
        brief: "The rescue signal comes from the ridge. Watch for hover drones that skate through cryo fire.",
        cash: 380,
        roads: &[
            &[(1,14),(6,14),(10,4),(15,14),(20,4),(25,14),(30,14)],
        ],
        pads: &[(5,11),(10,10),(13,5),(15,9),(17,14),(20,9),(23,5),(24,15),(27,11),(4,16)],
        orders: &[Sprint,Flyby,Tanks,Shield,Riders,Escort,Swarm,Feint,Wedge,Tailwind],
    },
    Plan {
        name: "Firewatch",
        brief: "A second distress flare rises in the south. Hold both ends of the logging road.",
        cash: 400,
        roads: &[
            &[(1,3),(10,3),(10,10),(19,10),(19,4),(30,4)],
            &[(1,10),(6,10),(6,15),(16,15),(19,10),(19,4),(30,4)],
        ],
        pads: &[(4,6),(8,7),(13,5),(12,12),(8,13),(4,15),(16,7),(19,14),(22,8),(23,2),(27,6)],
        orders: &[Patrol,Fork,Chase,Swarm,Escort,Screen,Ambush,Riders,Wedge,SiegeTrain],
    },
    Plan {
        name: "The Corkscrew",
        brief: "The old logging trucks still use the hairpin. Defend the inside of the turn.",
        cash: 390,
        roads: &[
            &[(1,12),(13,12),(13,4),(5,4),(5,8),(20,8),(20,15),(26,15),(26,6),(30,6)],
        ],
        pads: &[(4,10),(8,6),(9,10),(11,15),(15,5),(16,10),(18,14),(22,6),(23,12),(28,11),(25,3)],
        orders: &[Tanks,Pack,Flyby,Escort,Sprint,Screen,Ambush,Swarm,Hospital,Avalanche,Hammer],
    },
    Plan {
        name: "Hush Valley",
        brief: "Jammer vans disrupt nearby weapons. Put a long gun on the far slope.",
        cash: 430,
        roads: &[
            &[(1,4),(6,4),(11,9),(18,9),(22,4),(25,4),(28,9),(30,9)],
            &[(1,14),(6,14),(11,9),(18,9),(22,14),(25,14),(28,9),(30,9)],
        ],
        pads: &[(5,7),(5,11),(10,5),(10,13),(13,7),(16,11),(20,9),(23,6),(23,12),(26,9),(27,15)],
        orders: &[Fork,Blackout,Feint,Screen,Pulse,Sprint,Escort,Swarm,Static,Anvil,Outage],
    },
    Plan {
        name: "Three Sisters",
        brief: "Three mountain roads feed the same narrow gorge. Save a strike for the merge.",
        cash: 470,
        roads: &[
            &[(1,3),(12,3),(17,9),(25,9),(30,6)],
            &[(1,9),(17,9),(25,9),(30,6)],
            &[(1,15),(12,15),(17,9),(25,9),(30,6)],
        ],
        pads: &[(6,5),(7,12),(11,6),(11,12),(16,4),(16,14),(18,7),(19,11),(22,6),(23,12),(26,5),(28,10)],
        orders: &[Patrol,Fork,Tanks,Ambush,Static,Anvil,Crosswind,Pulse,Tailwind,Hospital,Chase,Evacuation],
    },
    Plan {
        name: "Cable House",
        brief: "The crews are on the last cable car. Break the siege at the upper station.",
        cash: 450,
        roads: &[
            &[(1,5),(6,5),(6,14),(14,14),(14,5),(24,5),(24,12),(30,12)],
            &[(1,5),(15,5),(15,14),(24,14),(24,12),(30,12)],
        ],
        pads: &[(4,8),(4,13),(8,7),(9,12),(12,9),(16,3),(17,7),(17,12),(21,9),(21,16),(26,6),(27,14)],
        orders: &[Chase,Repairs,Blackout,Wedge,Swarm,Escort,Ambush,Riders,Screen,Breakers,SiegeTrain,Hammer],
    },
    // The Green Reach
    Plan {
        name: "Floodgate Nine",
        brief: "The river has cut the bank in two. Cover the spillway from the middle island.",
        cash: 410,
        roads: &[
            &[(1,8),(9,8),(9,3),(19,3),(19,8),(24,8),(24,13),(30,13)],
            &[(1,8),(9,8),(9,13),(19,13),(19,8),(24,8),(24,13),(30,13)],
        ],
        pads: &[(4,6),(6,11),(11,5),(11,10),(15,5),(15,11),(17,8),(21,4),(21,11),(23,15),(26,9),(27,15)],
        orders: &[Patrol,Chase,Static,Screen,Feint,Flyby,Breakers,Anvil,Swarm,Repairs,Pulse,Evacuation,Outage],
    },
    Plan {
        name: "Kite Beach",
        brief: "Drones ride the sea breeze past the ferry terminal. Guard the long straight.",
        cash: 450,
        roads: &[
            &[(1,13),(7,13),(18,3),(26,3),(26,10),(30,10)],
            &[(1,5),(5,5),(15,15),(23,15),(26,10),(30,10)],
        ],
        pads: &[(5,8),(5,11),(9,14),(11,7),(14,10),(14,3),(17,13),(20,7),(21,12),(23,5),(24,9),(28,6),(27,14)],
        orders: &[Flyby,Sprint,Riders,Chase,Escort,Swarm,Tailwind,Screen,Static,Crosswind,Hospital,Swarm,Horizon],
    },
    Plan {
        name: "Lockstep",
        brief: "Scout bikes have found a shortcut across the lock gates. Move guns between the two crossings.",
        cash: 440,
        roads: &[
            &[(1,3),(8,3),(8,14),(15,14),(15,4),(22,4),(22,14),(30,14)],
            &[(1,9),(26,9),(26,14),(30,14)],
        ],
        pads: &[(4,5),(5,11),(10,6),(10,12),(13,11),(13,5),(17,7),(18,12),(20,2),(24,6),(24,12),(28,9)],
        orders: &[Feint,Sprint,Fork,Ambush,Wedge,Anvil,Static,Flyby,Hammer,Swarm,Riders,Escort,Avalanche,Breakers],
    },
    Plan {
        name: "Oxbow",
        brief: "The waters have left a single causeway open. They will send the whole column down it.",
        cash: 410,
        roads: &[
            &[(1,4),(5,4),(5,14),(25,14),(25,4),(12,4),(12,9),(30,9)],
        ],
        pads: &[(3,9),(7,6),(7,12),(10,9),(13,12),(15,6),(18,11),(21,6),(22,12),(26,15),(27,6),(28,12)],
        orders: &[Pack,Shield,Escort,Riders,Blackout,Hospital,Swarm,SiegeTrain,Outage,Ambush,Siege,Breakers,Avalanche,Hammer],
    },
    Plan {
        name: "The Narrows",
        brief: "Two crossings and a service road lie between the convoy and the ferry ramps.",
        cash: 480,
        roads: &[
            &[(1,4),(8,4),(12,13),(20,13),(25,7),(30,7)],
            &[(1,14),(8,14),(12,5),(20,5),(25,7),(30,7)],
            &[(1,9),(6,9),(10,5),(20,5),(22,9),(25,7),(30,7)],
        ],
        pads: &[(5,6),(5,12),(8,10),(11,2),(13,8),(14,11),(16,8),(17,15),(19,10),(22,3),(24,12),(26,5),(27,10)],
        orders: &[Fork,Tanks,Pulse,Sprint,Anvil,Ambush,Screen,Tailwind,Chase,Breakers,Horizon,Escort,Static,Evacuation,Hammer],
    },
    Plan {
        name: "Cast Off",
        brief: "The last ferry is backing out. Two siege engines are racing to the landing.",
        cash: 470,
        roads: &[
            &[(1,13),(7,13),(12,4),(19,4),(23,13),(30,13)],
            &[(1,5),(7,5),(12,14),(18,14),(22,5),(26,5),(26,13),(30,13)],
        ],
        pads: &[(4,7),(5,11),(9,3),(9,15),(12,9),(14,6),(15,12),(18,8),(20,15),(21,3),(23,9),(26,15),(28,7)],
        orders: &[Flyby,Chase,Screen,Blackout,Escort,Swarm,Static,Hammer,Ambush,Riders,Anvil,Crosswind,SiegeTrain,Breakers,Twins],
    },
    // Glass Strait
    Plan {
        name: "Blue Lantern",
        brief: "The icebreaker needs the harbor lights. Expect a wide front that closes into a single column.",
        cash: 460,
        roads: &[
            &[(1,4),(10,4),(15,9),(19,9),(24,4),(30,4)],
            &[(1,14),(10,14),(15,9),(19,9),(24,14),(27,14),(27,4),(30,4)],
        ],
        pads: &[(4,6),(5,12),(8,8),(10,11),(13,4),(14,14),(16,7),(17,11),(21,4),(22,9),(22,15),(25,11),(25,6)],
        orders: &[Fork,Riders,Flurry,Wedge,Static,Tanks,Floes,Ambush,Whiteout,Anvil,Outage,Escort,Siege,Swarm,Icebreaker],
    },
    Plan {
        name: "Shatter Shelf",
        brief: "The main road has cracked into three branches. Watch the convoy change course halfway through.",
        cash: 490,
        roads: &[
            &[(1,9),(7,9),(10,3),(22,3),(25,9),(30,9)],
            &[(1,9),(7,9),(13,6),(19,12),(25,9),(30,9)],
            &[(1,9),(7,9),(10,15),(22,15),(25,9),(30,9)],
        ],
        pads: &[(4,7),(4,11),(7,4),(7,14),(11,10),(13,13),(15,5),(16,12),(19,6),(21,9),(24,3),(25,14),(27,7),(28,12)],
        orders: &[Pack,Flurry,Feint,Shield,Floes,Anvil,Swarm,Ambush,Hospital,Static,Breakers,Whiteout,Escort,Horizon,SiegeTrain],
    },
    Plan {
        name: "Southbound",
        brief: "The ice road runs both ways. Hold the narrow waist where the trucks pass one another.",
        cash: 470,
        roads: &[
            &[(1,4),(10,4),(10,9),(21,9),(21,14),(26,14),(26,9),(30,9)],
            &[(1,14),(15,14),(21,10),(10,10),(15,4),(26,4),(26,9),(30,9)],
        ],
        pads: &[(5,6),(5,12),(8,9),(11,12),(13,3),(15,7),(14,12),(19,6),(20,15),(23,7),(23,12),(26,2),(28,13)],
        orders: &[Tanks,Sprint,Fork,Pulse,Riders,Screen,Floes,Swarm,Anvil,Whiteout,SiegeTrain,Ambush,Icebreaker,Static,Flurry,Avalanche],
    },
    Plan {
        name: "Dead Reckoning",
        brief: "The foghorn has failed. Keep the radio tower clear of jammers as the ship rounds the cape.",
        cash: 450,
        roads: &[
            &[(1,12),(6,12),(11,4),(18,4),(23,12),(30,12)],
            &[(1,12),(6,12),(13,15),(19,15),(23,7),(30,7),(30,12)],
        ],
        pads: &[(4,9),(5,15),(9,11),(8,5),(12,7),(14,13),(16,6),(18,10),(21,4),(22,15),(25,9),(27,5),(27,14)],
        orders: &[Blackout,Chase,Static,Escort,Flyby,Pulse,Hospital,Outage,Feint,Whiteout,Floes,Anvil,Horizon,Breakers,Static,Icebreaker],
    },
    Plan {
        name: "Long Night",
        brief: "Three convoys are making for the lighthouse. One will try the direct route along the coast.",
        cash: 500,
        roads: &[
            &[(1,3),(8,3),(13,10),(19,10),(25,4),(30,4)],
            &[(1,10),(8,10),(13,3),(19,3),(25,10),(30,10),(30,4)],
            &[(1,15),(25,15),(25,4),(30,4)],
        ],
        pads: &[(5,5),(6,8),(7,13),(10,11),(11,2),(14,7),(15,13),(17,5),(18,12),(19,7),(23,11),(23,2),(27,7),(28,14)],
        orders: &[Sprint,Fork,Riders,Flurry,Screen,Pulse,Feint,Tailwind,Icebreaker,Floes,Chase,SiegeTrain,Swarm,Outage,Whiteout,Avalanche,Hammer],
    },
    Plan {
        name: "Landfall",
        brief: "Home is in sight. Two siege crews are laying a trap at the quay.",
        cash: 480,
        roads: &[
            &[(1,4),(6,4),(6,10),(22,10),(22,4),(27,4),(27,9),(30,9)],
            &[(1,15),(12,15),(12,4),(17,4),(17,15),(27,15),(27,9),(30,9)],
        ],
        pads: &[(4,8),(5,13),(8,6),(9,12),(10,3),(14,6),(14,12),(17,2),(19,7),(20,13),(24,8),(24,13),(27,2),(29,15)],
        orders: &[Anvil,Flurry,Fork,Screen,Ambush,Whiteout,Escort,Icebreaker,Riders,Static,SiegeTrain,Swarm,Hospital,Floes,Outage,Crosswind,Twins],
    },
    // Cinder Belt
    Plan {
        name: "Slag Run",
        brief: "The foundry is shipping fresh armor. Watch the narrow chute where the service roads meet.",
        cash: 460,
        roads: &[
            &[(1,4),(7,4),(14,11),(19,11),(19,4),(25,4),(25,12),(30,12)],
            &[(1,14),(10,14),(15,6),(19,6),(19,4),(25,4),(25,12),(30,12)],
        ],
        pads: &[(4,6),(5,12),(8,9),(10,4),(11,16),(14,14),(16,8),(17,4),(20,13),(22,7),(23,11),(26,15),(28,6)],
        orders: &[Tanks,Chase,Ash,Wedge,Feint,Ambush,Furnace,Riders,Blackout,Hammer,Hospital,Wildfire,Anvil,Escort,Pulse,Avalanche,Molten],
    },
    Plan {
        name: "Spindle",
        brief: "The mill still turns. Vehicles spiral past the same emplacements on their way to the core.",
        cash: 430,
        roads: &[
            &[(1,9),(8,9),(8,2),(26,2),(26,15),(4,15),(4,6),(20,6),(20,11),(30,11)],
        ],
        pads: &[(6,4),(6,12),(10,11),(11,4),(13,8),(14,13),(17,4),(18,9),(19,13),(22,6),(23,13),(24,9),(28,5),(28,15)],
        orders: &[Pack,Flyby,Shield,Pulse,Swarm,Hospital,Siege,Ash,Outage,Escort,Wildfire,SiegeTrain,Riders,Breakers,Furnace,Molten,Hammer],
    },
    Plan {
        name: "Smelter Row",
        brief: "Three plants share a loading dock. The repair crews are working overtime.",
        cash: 500,
        roads: &[
            &[(1,4),(6,4),(6,12),(13,12),(17,5),(24,5),(24,10),(30,10)],
            &[(1,15),(10,15),(10,5),(17,5),(21,12),(24,10),(30,10)],
            &[(1,9),(6,9),(6,12),(13,12),(17,5),(21,12),(24,10),(30,10)],
        ],
        pads: &[(4,6),(4,12),(8,7),(8,10),(12,8),(13,15),(15,3),(17,10),(19,14),(21,7),(23,13),(26,6),(27,12)],
        orders: &[Fork,Repairs,Static,Chase,Escort,Swarm,Screen,Evacuation,Siege,Ash,Ambush,Horizon,Breakers,Hospital,Crosswind,SiegeTrain,Wildfire,Hammer],
    },
    Plan {
        name: "Fault Line",
        brief: "The north road is twice as long as the shortcut. Pivot fast when the outriders break cover.",
        cash: 490,
        roads: &[
            &[(1,5),(7,5),(7,15),(16,15),(16,3),(23,3),(23,15),(28,15),(28,9),(30,9)],
            &[(1,9),(30,9)],
        ],
        pads: &[(4,7),(5,11),(9,5),(10,12),(13,7),(14,12),(18,6),(19,11),(21,14),(21,6),(25,12),(27,4)],
        orders: &[Sprint,Feint,Chase,Ambush,Riders,Anvil,Wildfire,Screen,Avalanche,Pulse,Hammer,Ash,Swarm,Furnace,Breakers,Crosswind,Outage,Molten],
    },
    Plan {
        name: "Pressure Test",
        brief: "Keep the pressure valves open. Armor and jammer vans will bear down on all three entrances.",
        cash: 520,
        roads: &[
            &[(1,4),(14,4),(21,12),(25,12),(25,8),(30,8)],
            &[(1,9),(7,9),(11,15),(19,15),(25,8),(30,8)],
            &[(1,15),(7,15),(11,9),(19,9),(23,4),(27,4),(27,8),(30,8)],
        ],
        pads: &[(4,6),(5,12),(8,6),(10,16),(12,12),(14,7),(16,12),(18,4),(22,14),(26,14),(25,2),(27,11)],
        orders: &[Fork,Anvil,Static,Wedge,Swarm,Chase,Outage,Siege,Screen,Ash,Evacuation,Ambush,Wildfire,Horizon,SiegeTrain,Avalanche,Furnace,Molten,Twins],
    },
    Plan {
        name: "Furnace Zero",
        brief: "The last plant is going cold. Stop the siege engines carrying its final shipment.",
        cash: 500,
        roads: &[
            &[(1,4),(5,4),(11,14),(17,14),(22,4),(26,4),(26,10),(30,10)],
            &[(1,14),(5,14),(11,4),(17,4),(22,14),(26,14),(26,10),(30,10)],
        ],
        pads: &[(4,7),(4,11),(8,3),(8,15),(11,9),(14,6),(14,12),(17,9),(20,3),(20,15),(23,8),(24,11),(28,5),(28,14)],
        orders: &[Tanks,Riders,Ash,Shield,Breakers,Static,Swarm,Hospital,Hammer,Anvil,Wildfire,Escort,Outage,SiegeTrain,Horizon,Avalanche,Furnace,Molten,Twins],
    },
    // Violet Hour
    Plan {
        name: "Echo Station",
        brief: "A familiar call sign returns from the west. Protect the two repeater masts from mirrored columns.",
        cash: 480,
        roads: &[
            &[(1,5),(12,5),(12,13),(20,13),(20,5),(30,5)],
            &[(1,13),(8,13),(8,9),(24,9),(24,5),(30,5)],
        ],
        pads: &[(5,7),(5,11),(8,15),(10,3),(10,11),(14,7),(14,11),(17,15),(18,7),(18,11),(22,3),(22,11),(26,8),(27,3)],
        orders: &[Fork,Riders,Echo,Anvil,Screen,Ash,Mirror,Pulse,Ambush,Hammer,Outage,Flurry,SiegeTrain,Crosswind,Furnace,Eclipse,Hospital,Dawn],
    },
    Plan {
        name: "Listening Post",
        brief: "All three approaches are on the same frequency. Be ready to shift fire after the opening rush.",
        cash: 520,
        roads: &[
            &[(1,4),(7,4),(17,14),(23,14),(26,9),(30,9)],
            &[(1,9),(12,9),(18,4),(23,4),(26,9),(30,9)],
            &[(1,14),(7,14),(12,9),(20,9),(26,9),(30,9)],
        ],
        pads: &[(4,6),(5,12),(8,2),(9,15),(12,5),(13,14),(17,11),(18,7),(19,16),(21,11),(22,6),(25,14),(28,6),(28,12)],
        orders: &[Flyby,Feint,Static,Fork,Ambush,Wildfire,Escort,Floes,Echo,Siege,Screen,Flurry,Whiteout,Anvil,Molten,Outage,Horizon,Mirror,Hammer],
    },
    Plan {
        name: "Signal Ghost",
        brief: "A false distress call is drawing traffic to the southern spur. Hold the loop and the bypass.",
        cash: 500,
        roads: &[
            &[(1,4),(6,4),(6,13),(22,13),(22,4),(12,4),(12,8),(26,8),(26,14),(30,14)],
            &[(1,13),(6,13),(12,8),(26,8),(26,14),(30,14)],
        ],
        pads: &[(3,7),(4,10),(8,5),(9,8),(11,11),(14,6),(14,15),(17,10),(19,6),(21,15),(24,5),(24,11),(27,7),(28,11)],
        orders: &[Feint,Flyby,Echo,Chase,Shield,Blackout,Ambush,Wildfire,Hammer,Escort,Horizon,Mirror,Static,Furnace,Breakers,Whiteout,SiegeTrain,Eclipse,Twins],
    },
    Plan {
        name: "The Meridian",
        brief: "The two divisions will trade roads at every crossing. Fire down the long axis of the line.",
        cash: 500,
        roads: &[
            &[(1,4),(5,4),(11,14),(18,4),(24,14),(27,9),(30,9)],
            &[(1,14),(5,14),(11,4),(18,14),(24,4),(27,9),(30,9)],
        ],
        pads: &[(4,7),(4,11),(8,3),(8,15),(11,9),(14,4),(14,14),(18,9),(21,4),(21,14),(24,9),(27,4),(27,14)],
        orders: &[Sprint,Fork,Mirror,Flurry,Pulse,Chase,Furnace,Swarm,Anvil,Icebreaker,Echo,Screen,Ash,Ambush,Horizon,Molten,SiegeTrain,Eclipse,Dawn,Twins],
    },
    Plan {
        name: "Night Shift",
        brief: "The jammers are back in force. Give the engineers one quiet minute to align the dishes.",
        cash: 520,
        roads: &[
            &[(1,3),(10,3),(10,15),(19,15),(19,3),(26,3),(26,10),(30,10)],
            &[(1,15),(6,15),(6,7),(24,7),(24,10),(30,10)],
            &[(1,10),(14,10),(14,4),(18,4),(18,15),(26,15),(26,10),(30,10)],
        ],
        pads: &[(4,5),(4,12),(8,5),(8,13),(12,5),(12,12),(14,2),(16,10),(17,2),(16,13),(21,5),(21,11),(24,13),(28,6),(28,15)],
        orders: &[Blackout,Fork,Static,Riders,Whiteout,Anvil,Ash,Escort,Outage,Hammer,Mirror,Echo,Wildfire,Breakers,Hospital,Molten,Pulse,Horizon,Eclipse,Twins],
    },
    Plan {
        name: "All Stations",
        brief: "From the wells to the ice fields, every relay is listening. Keep the transmitter alive until dawn.",
        cash: 520,
        roads: &[
            &[(1,4),(8,4),(8,14),(16,14),(16,4),(23,4),(23,9),(30,9)],
            &[(1,9),(11,9),(16,4),(23,4),(23,9),(30,9)],
            &[(1,14),(7,14),(7,4),(17,4),(17,14),(23,14),(23,9),(30,9)],
        ],
        pads: &[(4,6),(4,12),(7,2),(10,6),(10,12),(13,2),(13,11),(14,16),(19,7),(19,12),(21,9),(23,2),(25,13),(26,6),(28,12)],
        orders: &[Fork,Flurry,Chase,Ash,Screen,Siege,Mirror,Riders,Furnace,Echo,Whiteout,Icebreaker,Evacuation,Wildfire,Outage,Twins,Molten,Eclipse,Dawn,LastStand],
    },
];
