# WRAPP file format

All integer fields are little-endian values.

## Layout

```
magic: "WRAPP\0"
version: u32
compressed frames
frame table
footer
```

### Compressed data

The compressed data is a concatenation of independent Zstandard frames.
Concatenating all frames' decompressed contents forms one logical byte stream containing the file data, followed by the index table.

### Index table

The index table is stored at the end of the logical decompressed stream:

```
entries:
    file_offset: u64 // offset in the logical decompressed stream
    file_size: u64
    path_length: u64
    path: path_length bytes of UTF-8
index_table_offset: u64 // offset of the first entry in the logical stream
index_table_count: u64
```

### Frame table

```
compressed_offset: u64 // relative to the start of the compressed frames
compressed_size: u64
decompressed_size: u64
```

Frame entries are 24 bytes each and are stored in stream order.
The decompressed offset of a frame is the sum of all preceding `decompressed_size` values.

### Footer

```
data_size: u64 // total size of all compressed frames
frame_count: u64 // number of entries in the frame table
```
