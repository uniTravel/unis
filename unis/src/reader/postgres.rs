use rkyv::{
    Archive, Deserialize,
    de::Pool,
    rancor::{Error, Strategy},
};
use sqlx::PgPool;
use std::{marker::PhantomData, sync::OnceLock};
use uuid::Uuid;

use crate::{domain::Aggregate, reader::Store};

static PG: OnceLock<PgPool> = OnceLock::new();

pub struct Postgres<A>
where
    A: Aggregate,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
{
    _marker: PhantomData<A>,
}

impl<A> Store for Postgres<A>
where
    A: Aggregate,
    <A as Archive>::Archived: Deserialize<A, Strategy<Pool, Error>>,
{
    type A = A;

    async fn read(_agg_id: Uuid) -> Option<Self::A> {
        todo!()
    }

    async fn write(_aggs: ahash::AHashMap<Uuid, sqlx::types::Json<Self::A>>) -> Result<(), String> {
        todo!()
    }
}
