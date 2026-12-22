"""Tracking checks."""

from string import ascii_uppercase


def valid_code(text):
    return len(text) == 3 and all(letter in ascii_uppercase for letter in text)
