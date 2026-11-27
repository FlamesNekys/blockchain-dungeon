use std::mem::MaybeUninit;

/// Очередь на `N` мест без обращений к куче.
///
/// Условие, которое всегда выполняется: len всегда в пределах от 0 до N
pub struct RingBuffer<T, const N: usize> {
    slots: [MaybeUninit<T>; N],
    head: usize,
    len: usize,
}

impl<T, const N: usize> RingBuffer<T, N> {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            slots: [const { MaybeUninit::uninit() }; N],
            head: 0,
            len: 0,
        }
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub const fn is_full(&self) -> bool {
        self.len == N
    }

    pub const fn capacity(&self) -> usize {
        N
    }

    const fn slot_index(&self, position: usize) -> usize {
        (self.head + position) % N
    }

    /// Добавляет элемент в конец списка, если список еще не заполнен
    ///
    /// # Errors
    ///
    /// Возвращает значение обратно, если список уже полон (len == N)
    pub fn push_back(&mut self, value: T) -> Result<(), T> {
        if self.is_full() {
            return Err(value);
        }
        let index = self.slot_index(self.len);
        self.slots[index].write(value);
        self.len += 1;
        Ok(())
    }

    pub fn pop_front(&mut self) -> Option<T> {
        if self.is_empty() {
            return None;
        }
        let index = self.head;
        self.head = (self.head + 1) % N;
        self.len -= 1;

        // SAFETY: Выше проверено что буфер не пуст, значит, по условию, место head записано.
        // После вызова счётчики не считают это место занятым, поэтому вторая копия никогда не будет ни прочитана, ни уничтожена
        Some(unsafe { self.slots[index].assume_init_read() })
    }

    pub fn front(&self) -> Option<&T> {
        self.get(0)
    }

    pub fn get(&self, position: usize) -> Option<&T> {
        if position >= self.len {
            return None;
        }
        let index = self.slot_index(position);

        // SAFETY: По условию записи self.len мы всегда уверены в том, что если position < len значит слот точно записан.
        // Ссылка живёт не дольше self, поэтому пока она жива место не освободят
        Some(unsafe { self.slots[index].assume_init_ref() })
    }

    pub fn iter(&self) -> Iter<'_, T, N> {
        Iter {
            buffer: self,
            position: 0,
        }
    }
}

impl<T, const N: usize> Default for RingBuffer<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T, const N: usize> Drop for RingBuffer<T, N> {
    fn drop(&mut self) {
        let mut rest =
            std::mem::DropGuard::new(self, |buffer| while buffer.pop_front().is_some() {});
        while rest.pop_front().is_some() {}
    }
}

pub struct Iter<'a, T, const N: usize> {
    buffer: &'a RingBuffer<T, N>,
    position: usize,
}

impl<'a, T, const N: usize> Iterator for Iter<'a, T, N> {
    type Item = &'a T;

    fn next(&mut self) -> Option<Self::Item> {
        let value = self.buffer.get(self.position)?;
        self.position += 1;
        Some(value)
    }
}

impl<'a, T, const N: usize> IntoIterator for &'a RingBuffer<T, N> {
    type Item = &'a T;
    type IntoIter = Iter<'a, T, N>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
