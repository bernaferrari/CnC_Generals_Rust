// Values follow the public demo exports in evaluation/demo.rs.
export const courses = [
  { id: "gate", name: "Single gate", count: 24, path: "M19 0h3v10h-3zM19 16h3v10h-3z" },
  {
    id: "intersection",
    name: "Intersection",
    count: 36,
    path: "M0 0h15v8H0zM25 0h15v8H25zM0 18h15v8H0zM25 18h15v8H25z",
  },
  { id: "bypass", name: "Island bypass", count: 72, path: "M12 5h16v16H12z" },
  {
    id: "evacuation",
    name: "Evacuation",
    count: 432,
    path: "M13 0h2v6h-2zM13 9h2v10h-2zM13 22h2v4h-2zM24 0h2v4h-2zM24 7h2v9h-2zM24 19h2v7h-2z",
  },
  { id: "open", name: "Open field", count: 20, path: "" },
  {
    id: "armor",
    name: "Mixed armor",
    count: 16,
    path: "M19 0h3v7h-3zM19 8h3v7h-3zM19 19.5h3V26h-3z",
  },
]
export const mixedArmor = courses.findIndex(({ id }) => id === "armor")
