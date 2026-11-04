//! Typed operations, independent of scheduling and state ownership.
pub trait Stage<Input> {
    type Output;
    type Error;
    fn run(&mut self, input: Input) -> Result<Self::Output, Self::Error>;
    fn then<Next>(self, next: Next) -> Then<Self, Next>
    where
        Self: Sized,
        Next: Stage<Self::Output, Error = Self::Error>,
    {
        Then(self, next)
    }
}
pub struct Then<A, B>(pub A, pub B);
impl<Input, A, B> Stage<Input> for Then<A, B>
where
    A: Stage<Input>,
    B: Stage<A::Output, Error = A::Error>,
{
    type Output = B::Output;
    type Error = A::Error;
    fn run(&mut self, input: Input) -> Result<Self::Output, Self::Error> {
        self.1.run(self.0.run(input)?)
    }
}
