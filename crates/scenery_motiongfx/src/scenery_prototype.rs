//! Compile-checked seam prototype, before migrating every object builder.
//!
//! It implements this crate's traits for `scenery_2d` types, which the
//! orphan rule forbids in an integration test, so it stays a unit test.
//! Delete it once the real Scenery object builders cover this case.
use crate::{
    Input, ObjectDefinition, ObjectHandle, Property, Scene,
    SceneObject, World, WorldObject,
};
use motiongfx::prelude::ms;
use peniko::Color;
use scenery_2d::{Circle as CircleData, Id, World as Graphics};

struct Circle(ObjectDefinition<CircleData, Graphics>);

impl Circle {
    fn new(radius: impl Into<Input<Graphics, f64>>) -> Self {
        Self(ObjectDefinition::new(CircleData::new(0.0)).property(
            radius.into(),
            motiongfx::path!(CircleData.radius),
            radius_property,
        ))
    }

    fn fill(mut self, color: Color) -> Self {
        self.0.state_mut().fill = color;
        self
    }
}

fn radius_property(
    id: Id<CircleData>,
) -> Property<Id<CircleData>, CircleData, f64> {
    Property::new::<()>(id, motiongfx::path!(CircleData.radius))
}

impl SceneObject<Graphics> for Circle {
    type Handle = Id<CircleData>;
    fn insert_into(
        self,
        scene: &mut Scene<Graphics>,
    ) -> Self::Handle {
        self.0.insert_into(scene)
    }
}

impl SceneObject<Graphics> for CircleData {
    type Handle = Id<Self>;
    fn insert_into(
        self,
        scene: &mut Scene<Graphics>,
    ) -> Self::Handle {
        scene.model_mut().add(self)
    }
}

impl WorldObject<Id<CircleData>, Graphics> for CircleData {
    fn get(world: &World<Graphics>, id: Id<Self>) -> Option<&Self> {
        world.model().get(id)
    }
    fn get_mut(
        world: &mut World<Graphics>,
        id: Id<Self>,
    ) -> Option<&mut Self> {
        world.model_mut().get_mut(id)
    }
}

impl ObjectHandle<Graphics> for Id<CircleData> {
    type Id = Self;
    type State = CircleData;
    fn id(self) -> Self {
        self
    }
}

#[test]
fn inline_and_borrowed_computed_inputs_drive_plain_scenery_objects() {
    const SCALE: f64 = 2.0;
    const RED: Color = Color::from_rgb8(255, 0, 0);
    let mut scene = Scene::with_model(Graphics::new());
    let radius = crate::signal(3.0);
    let circle =
        scene.add(Circle::new(radius.map(|r| r * SCALE)).fill(RED));
    let reusable = radius.map(|r| r + 1.0);
    let second = scene.add(Circle::new(&reusable));
    let third = scene.add(Circle::new(&reusable));
    let fixed = scene.add(Circle::new(7.0));
    let mut compiled = scene.compile([radius.to(5.0).over(ms(100))]);
    assert_eq!(compiled.get(circle).radius, 6.0);
    compiled.sample(ms(100));
    assert_eq!(compiled.get(circle).radius, 10.0);
    assert_eq!(compiled.get(second).radius, 6.0);
    assert_eq!(compiled.get(third).radius, 6.0);
    assert_eq!(compiled.get(fixed).radius, 7.0);
    compiled.sample(ms(0));
    assert_eq!(compiled.get(circle).radius, 6.0);
    assert_eq!(compiled.get(second).radius, 4.0);
    assert_eq!(compiled.get(circle).fill, RED);
    assert_eq!(size_of_val(&circle), 8);
}
