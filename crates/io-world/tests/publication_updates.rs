use io_types::{AppearanceId, Vec3};
use io_world::{
    AnimationState, Axis, BodyKind, Collider, ColliderShape, Durability, Item, PhysicsBody,
    Renderable, Space, World, WorldSnapshot, WorldView,
};

fn compare(world: &World, view: &WorldSnapshot) {
    assert_eq!(world.items(), view.items());
    assert_eq!(world.revision(), view.revision());
    assert_eq!(world.spatial_revision(), view.spatial_revision());
    assert_eq!(world.navigation_revision(), view.navigation_revision());
    assert_eq!(world.changes().cursor(), view.changes().unwrap().cursor());
    assert_eq!(world.space().subdivisions(), view.space().subdivisions());
    for p in [
        Vec3::default(),
        Vec3::new(40., 0., 0.),
        Vec3::new(70., 0., 0.),
    ] {
        assert_eq!(world.query(p, 10.), view.query(p, 10.));
        assert_eq!(world.query_physical(p, 10.), view.query_physical(p, 10.));
    }
}

#[test]
fn updates_preserve_full_view_and_index_across_item_animation_and_physics_changes() {
    let mut body = PhysicsBody::new(BodyKind::Dynamic);
    body.gravity_scale = 0.;
    let mut world = World::new(
        Space::new(Vec3::new(200., 200., 200.)),
        vec![
            Item {
                id: 1,
                durability: Some(Durability::new(10, 10).unwrap()),
                ..Item::default()
            },
            Item {
                id: 2,
                animation: Some(AnimationState::looping(0)),
                renderable: Some(Renderable {
                    appearance_id: AppearanceId(1),
                    ..Renderable::default()
                }),
                ..Item::default()
            },
            Item {
                id: 3,
                physics_body: Some(body),
                collider: Some(Collider::new(ColliderShape::Sphere { radius: 0.5 })),
                ..Item::default()
            },
        ],
    );
    let mut view = world.snapshot();
    let frozen = view.clone();
    assert_eq!(world.take_publication_update().changed_item_count(), 0);
    assert!(world.set_pose(1, Vec3::new(40., 0., 0.), 0.));
    assert!(world.damage(1, 2));
    assert!(world.set_animation(2, AnimationState::looping(1)));
    assert!(world.apply_impulse(3, Vec3::new(1., 0., 0.), Vec3::default()));
    world.resize_units(Axis::A, 1);
    let update = world.take_publication_update();
    assert_eq!(update.changed_item_count(), 3);
    view.apply_update(update);
    compare(&world, &view);
    assert_eq!(frozen.item(1).unwrap().transform.anchor, Vec3::default());
    assert!(frozen.query(Vec3::new(40., 0., 0.), 1.).is_empty());

    for tick in 0..12 {
        world.simulate(&[1, 2], 1. / 60.);
        if tick == 3 {
            assert!(world.set_pose(1, Vec3::new(70., 0., 0.), 0.));
        }
        view.apply_update(world.take_publication_update());
        compare(&world, &view);
    }
}

#[test]
fn planning_and_render_views_can_skip_versions_without_losing_edits() {
    let items = (1..=129)
        .map(|id| Item {
            id,
            ..Item::default()
        })
        .collect();
    let mut world = World::new(Space::new(Vec3::new(500., 500., 500.)), items);
    let mut render = world.snapshot();
    assert!(world.set_pose(1, Vec3::new(90., 10., 0.), 0.));
    let planning = world.snapshot();
    let first = world.take_publication_update();
    let mut slow = first.clone().into_snapshot();
    assert!(std::ptr::eq(
        planning.item(1).unwrap(),
        slow.item(1).unwrap()
    ));
    assert!(world.set_pose(129, Vec3::new(130., 10., 0.), 0.));
    drop(world.take_publication_update());
    assert!(world.set_pose(1, Vec3::new(210., 10., 0.), 0.));
    let latest = world.take_publication_update();
    render.apply_update(latest.clone());
    slow.apply_update(latest);
    compare(&world, &render);
    compare(&world, &slow);
    assert_eq!(planning.item(1).unwrap().transform.anchor.x, 90.);
    assert_eq!(planning.item(129).unwrap().transform.anchor.x, 0.);
    assert_eq!(planning.query(Vec3::new(90., 10., 0.), 1.), [0]);
    assert!(render.query(Vec3::new(90., 10., 0.), 1.).is_empty());
    assert_eq!(render.query(Vec3::new(130., 10., 0.), 1.), [128]);
    assert_eq!(render.query(Vec3::new(210., 10., 0.), 1.), [0]);
    assert!(std::ptr::eq(
        planning.item(65).unwrap(),
        render.item(65).unwrap()
    ));
    assert!(std::ptr::eq(
        world.item(129).unwrap(),
        render.item(129).unwrap()
    ));
    assert!(!std::ptr::eq(
        planning.item(1).unwrap(),
        render.item(1).unwrap()
    ));
}
