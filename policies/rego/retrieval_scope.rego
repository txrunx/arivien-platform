# What may a question search? input: own_site, requested_site, corpora
package arivien.retrieval

import rego.v1

default allow := false

# Never another site, and only the kinds of sources in policy.json.
allow if {
	input.own_site != ""
	input.requested_site == input.own_site
	count(input.corpora) > 0
	every c in input.corpora { c in data.corpora }
}
