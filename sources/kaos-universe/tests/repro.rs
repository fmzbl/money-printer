mod support;
use support::World;

#[test]
fn repro_loom() {
    let world = World::new("repro");
    world.found("a1b2", "Planner");
    let registry = kaos_universe::universes::Registry::open_in(&world.universe_dir()).unwrap();
    let universe = registry.active();
    let one = r#"((# universe/cosmos)
  (found "Loom" "weave")
  (in-god "Loom" (
    (summon "Cataloguer" "catalogue")
    (summon "Redesigner" "redesign")
    (bind "Cataloguer" "Redesigner"))))"#;
    let casting = world.plan(&registry, &universe, "a1b2", one);
    println!(
        "one: {:?}",
        casting
            .map(|c| format!("{:?}", c.rites))
            .map_err(|e| e.chars().take(300).collect::<String>())
    );
}
