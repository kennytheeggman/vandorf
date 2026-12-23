package app

import (
	"context"
	"fmt"
	"strconv"
	"strings"
	"unicode"

	"example.com/slug/app/types"
)

func kind(c rune) int {
	switch {
	case c >= '0' && c <= '9':
		return 1
	case unicode.IsLetter(c):
		return 2
	}
	return 0
}

// The words and numbers of the title: runs of letters, in lower case, and
// runs of the digits 0 to 9.
func Parts(ctx context.Context, title string) ([]types.Part, error) {
	var runs []string
	last := ' '
	for _, c := range title {
		if kind(c) != 0 {
			if kind(c) != kind(last) {
				runs = append(runs, "")
			}
			runs[len(runs)-1] += strings.ToLower(string(c))
		}
		last = c
	}
	var out []types.Part
	for _, r := range runs {
		if r[0] < '0' || r[0] > '9' {
			out = append(out, types.Part{Tag: "Word", Word: r})
			continue
		}
		n, err := strconv.ParseInt(r, 10, 64)
		if err != nil {
			return nil, fmt.Errorf("%s is too large", r)
		}
		out = append(out, types.Part{Tag: "Number", Number: int(n)})
	}
	return out, nil
}

// The parts, joined with dashes.
func Join(ctx context.Context, parts []types.Part) (string, error) {
	var all []string
	for _, p := range parts {
		if p.Tag == "Number" {
			all = append(all, strconv.Itoa(p.Number))
		} else {
			all = append(all, p.Word)
		}
	}
	return strings.Join(all, "-"), nil
}

func Numbered(ctx context.Context, slug string, n int) (string, error) {
	return fmt.Sprintf("%s-%d", slug, n), nil
}
