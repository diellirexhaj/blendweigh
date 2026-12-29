# Changelog

## 0.1.0

First version.

- Opens .blend files without Blender and never writes to them: not compressed, gzip, Zstandard
- A map and a list of everything in the file, by size, with vertices, keyframes, shape keys, attributes and packed files
- Finds what no scene needs, what only a fake user keeps, and exact copies
- Tips for Blender, with how much they bring at most
- Compares two versions of a file
- Checks folders for large files and missing linked files
- `bweigh` does the same on the command line, with JSON, and checks limits in CI
