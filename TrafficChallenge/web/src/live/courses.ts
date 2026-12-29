// Values follow the public demo exports in evaluation/demo.rs.
export const courses = [
  {
    id: "gate",
    name: "Single gate",
    hint: "Send both squads through one gate. Watch which side gives way.",
    count: 24,
    path: "M19 0h3v10h-3zM19 16h3v10h-3z",
  },
  {
    id: "intersection",
    name: "Intersection",
    hint: "Move four squads through the crossroads without blocking the center.",
    count: 36,
    path: "M0 0h15v8H0zM25 0h15v8H25zM0 18h15v8H0zM25 18h15v8H25z",
  },
  {
    id: "bypass",
    name: "Island bypass",
    hint: "Split traffic around the island and keep the two exits moving.",
    count: 72,
    path: "M12 5h16v16H12z",
  },
  {
    id: "evacuation",
    name: "Evacuation",
    hint: "Guide 432 units through staggered exits. Look for queues at the gaps.",
    count: 432,
    path: "M13 0h2v6h-2zM13 9h2v10h-2zM13 22h2v4h-2zM24 0h2v4h-2zM24 7h2v9h-2zM24 19h2v7h-2z",
  },
  {
    id: "open",
    name: "Open field",
    hint: "Practice redirecting a squad and watch how it turns into position.",
    count: 20,
    path: "",
  },
  {
    id: "mixed-armor",
    name: "Mixed armor",
    hint: "Try the upper gap with light tanks. Heavy tanks need the wider road.",
    count: 16,
    path: "M19 0h3v7h-3zM19 8h3v7h-3zM19 19.5h3V26h-3z",
  },
  {
    id: "passing",
    name: "Passing lane",
    count: 15,
    hint: "Get the scouts past the slow column before opposing traffic reaches the merge.",
    path: "M11 0h11v8h-11zM11 9h11v3.5h-11zM11 14h11v12h-11zM27 0h2v11h-2zM27 14h2v12h-2z",
  },
  {
    id: "backout",
    name: "Back out",
    count: 9,
    hint: "The heavy tanks must reverse out of their bays. Watch for scouts crossing behind them.",
    path: "M18 0h22v6H18zM18 8h22v4H18zM18 14h22v4H18zM18 20h22v6H18z",
  },
  {
    id: "regroup",
    name: "Regroup",
    count: 16,
    hint: "Reunite the split platoon at the ridge. At 16 seconds, it gets new orders across the pass.",
    path: "M0 8h16v10H0zM27 0h2v11h-2zM27 15h2v11h-2z",
  },
  {
    id: "right-of-way",
    name: "Right of way",
    count: 19,
    hint: "Keep the bridge clear for the heavy reinforcements. They have priority once released.",
    path: "M17 0h6v11.5h-6zM17 14.5h6V26h-6z",
  },
]
export const mixedArmor = courses.findIndex(({ id }) => id === "mixed-armor")
