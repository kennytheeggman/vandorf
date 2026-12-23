package app

import (
	"context"
	"testing"
)

func TestHidden(t *testing.T) {
	taken := map[string]int{"used": 2}
	for title, want := range map[string]string{
		"Top 10 Cats!": "top-10-cats",
		"": "untitled",
		" -- ": "untitled",
		"a1b 007": "a-1-b-7",
		"Été à Nîmes": "été-à-nîmes",
		"Used": "used-3",
	} {
		got, err := RunSlug(context.Background(), title, taken)
		if err != nil || got != want {
			t.Errorf("%q: %q, %v; want %q", title, got, err, want)
		}
	}
	if _, err := RunSlug(context.Background(), "99999999999999999999", taken); err == nil {
		t.Error("a number that's too large isn't an error")
	}
}
