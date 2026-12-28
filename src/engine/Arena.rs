use slotmap::SlotMap;



pub struct Arena<T, Key>
where 
    Key: slotmap::Key
{
    keymap: SlotMap<Key, usize>,
    storage: Vec<(T, Key)>
}


impl <T, Key>Arena<T, Key>
where 
    Key: slotmap::Key
{
    pub fn new() -> Arena<T, Key> {
        Arena { keymap: SlotMap::with_key(), storage: Vec::new() }
    }

    pub fn push(&mut self, value: T) -> Key {
        let key = self.keymap.insert( self.storage.len() );
        self.storage.push( (value, key ) );
        key
    }
}
