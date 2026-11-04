//! Conservative padded segment queries over existing collision geometry.
use crate::{
    geometry::{segment_box, segment_collider, Boundary},
    WorldView,
};
use io_types::{Bounds, Vec3};

#[derive(Clone, Copy, Debug)]
pub struct CastContact {
    pub item: u64,
    pub fraction: f32,
    pub point: Vec3,
    pub normal: Option<Vec3>,
}

/// Returns the first character body or physical collider on a padded segment.
/// Box padding is conservative at corners. Characters use their collision bounds,
/// not their render meshes. Scenery participates even when it has no game behavior.
pub fn cast_padded_segment(
    world: &dyn WorldView,
    exclude: u64,
    start: Vec3,
    end: Vec3,
    radius: f32,
) -> Result<Option<CastContact>, String> {
    let delta = end - start;
    if !start.finite()
        || !end.finite()
        || !delta.finite()
        || !delta.dot(delta).is_finite()
        || !radius.is_finite()
        || !(0. ..=4.).contains(&radius)
    {
        return Err("invalid padded segment".into());
    }
    let mut nearest: Option<CastContact> = None;
    for index in world.query(
        (start + end).scaled(0.5),
        delta.dot(delta).sqrt() * 0.5 + radius,
    ) {
        let item = &world.items()[index];
        if item.id == exclude {
            continue;
        }
        let hit = if let Some(body) = item.character_body {
            let b = body.bounds_at(item.transform.anchor);
            let pad = Vec3::new(radius, radius, radius);
            segment_box(
                start,
                delta,
                Bounds {
                    min: b.min - pad,
                    max: b.max + pad,
                },
                Boundary::Closed,
            )
        } else if let Some(collider) = &item.collider {
            segment_collider(&item.transform, collider, start, delta, radius)
        } else {
            None
        };
        if let Some(hit) = hit {
            let fraction = hit.fraction as f32;
            if nearest
                .is_none_or(|n| fraction < n.fraction || fraction == n.fraction && item.id < n.item)
            {
                let center = start + delta.scaled(fraction);
                nearest = Some(CastContact {
                    item: item.id,
                    fraction,
                    point: center - hit.normal.unwrap_or_default().scaled(radius),
                    normal: hit.normal,
                });
            }
        }
    }
    Ok(nearest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Collider, ColliderShape, Item, Space, Transform, World};

    fn fixture() -> World {
        let items = [1, 2, 3]
            .into_iter()
            .map(|id| Item {
                id,
                transform: Transform::new(
                    Vec3::new(id as f32 * 2., 0., 0.),
                    Vec3::new(1., 1., 1.),
                    0.,
                )
                .unwrap(),
                collider: Some(Collider::new(ColliderShape::Box {
                    half_extents: Vec3::new(0.5, 0.5, 0.5),
                })),
                physics_body: Some(crate::PhysicsBody::new(crate::BodyKind::Static)),
                ..Default::default()
            })
            .collect();
        World::new(Space::new(Vec3::new(20., 20., 20.)), items)
    }

    #[test]
    fn first_contact_blocks_those_behind_it_and_excludes_the_source() {
        let world = fixture();
        let hit = cast_padded_segment(&world, 1, Vec3::default(), Vec3::new(8., 0., 0.), 0.1)
            .unwrap()
            .unwrap();
        assert_eq!(hit.item, 2);
        assert!((hit.fraction - 3.4 / 8.).abs() < 1e-5);
        assert!((hit.point.x - 3.5).abs() < 1e-5);
    }

    #[test]
    fn padding_is_bounded_and_invalid_input_is_rejected() {
        let world = fixture();
        assert!(cast_padded_segment(
            &world,
            0,
            Vec3::new(0., 0.7, 0.),
            Vec3::new(8., 0.7, 0.),
            0.1
        )
        .unwrap()
        .is_none());
        assert!(
            cast_padded_segment(&world, 0, Vec3::default(), Vec3::new(f32::NAN, 0., 0.), 0.1)
                .is_err()
        );
        assert!(cast_padded_segment(&world, 0, Vec3::default(), Vec3::default(), -1.).is_err());
    }
}
