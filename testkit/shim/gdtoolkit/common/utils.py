"""Subset of gdtoolkit.common.utils needed by the official linter tests."""


def get_line(node):
    """Return the 1-based line number of a shim Problem (or a node)."""
    return node.line


def get_end_line(node):
    return getattr(node, "end_line", node.line)


def get_column(node):
    return getattr(node, "column", 0)
