use arrayvec::ArrayVec;

pub const ALPHABET_SIZE: usize = 63; // 0-9, a-z, A-Z + 1 for terminator

#[derive(Debug)]
struct Node<T> {
    bitmap: u64,
    children: ArrayVec<T, ALPHABET_SIZE>, // If bit x is active, T is the value corresponding to x. In our Trie, T stores the index into the global vec of nodes corresponding to a child node
    visits: usize,
}

impl<T: Copy> Node<T> {
    pub fn new() -> Self {
        Self {
            bitmap: 0,
            children: ArrayVec::new(),
            visits: 0,
        }
    }

    /// Return Some(T) if there is already a value at idx, otherwise insert next at idx
    pub fn get_or_insert(&mut self, idx: u8, next: T) -> Option<T> {
        let bit_mask = 1 << idx;
        let child_arr_idx = (self.bitmap & (bit_mask - 1)).count_ones() as usize;

        if (self.bitmap & bit_mask) != 0 {
            Some(self.children[child_arr_idx])
        } else {
            self.bitmap |= bit_mask;
            self.children.insert(child_arr_idx, next);
            None
        }
    }

    pub fn get(&self, idx: u8) -> Option<T> {
        let bit_mask = 1 << idx;
        let child_arr_idx = (self.bitmap & (bit_mask - 1)).count_ones() as usize;

        ((self.bitmap & bit_mask) != 0).then_some(self.children[child_arr_idx])
    }
}

#[derive(Debug)]

pub struct BitwiseTrie {
    nodes: Vec<(Node<usize>, usize)>, // node, values under this path
}

impl BitwiseTrie {
    pub fn new() -> Self {
        Self {
            nodes: vec![(Node::new(), 0)],
        }
    }

    /// Maps a-z, A-Z, 0-9 to 0..61
    #[inline]
    fn char_to_bit(c: char) -> u8 {
        match c {
            'a'..='z' => c as u8 - b'a',      // 0..25
            'A'..='Z' => c as u8 - b'A' + 26, // 26..51
            '0'..='9' => c as u8 - b'0' + 52, // 52..61
            _ => 62,                          // invalid
        }
    }

    pub fn insert(&mut self, s: &str) {
        let mut curr_idx = 0;

        for c in s.chars() {
            let bit_pos = Self::char_to_bit(c);

            let new_node_idx = self.nodes.len();

            curr_idx = if let Some(global_idx) =
                self.nodes[curr_idx].0.get_or_insert(bit_pos, new_node_idx)
            {
                global_idx
            } else {
                self.nodes.push((Node::new(), 0));
                new_node_idx
            };

            self.nodes[curr_idx].1 += 1;
        }
    }

    pub fn find_prefix_len(&self, s: &str) -> Option<usize> {
        let mut curr = &self.nodes[0];
        let mut len = 0;

        for c in s.chars() {
            let bit_pos = Self::char_to_bit(c);

            curr = &self.nodes[curr.0.get(bit_pos)?];
            len += 1;

            if curr.1 == 1 {
                return Some(len);
            }
        }
        None
    }
}

pub fn solve_prefix_lengths(inputs: Vec<String>, avoid: &[&str]) -> Vec<usize> {
    let mut root = BitwiseTrie::new();

    // Step 1: Build the Trie
    for s in &inputs {
        root.insert(s);
    }
    for s in avoid {
        root.insert(s);
    }

    // Step 2: Query the Trie for each string
    inputs
        .iter()
        .map(|s| root.find_prefix_len(s).unwrap_or(0))
        .collect()
}
