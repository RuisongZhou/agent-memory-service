#include <zvec/c_api.h>
#include <stdlib.h>

// Keep all handles and result buffers on the allocating side of the C ABI.
static bool add_field(zvec_collection_schema_t *schema, const char *name, bool text) {
    zvec_index_params_t *params = zvec_index_params_create(
        text ? ZVEC_INDEX_TYPE_FTS : ZVEC_INDEX_TYPE_INVERT);
    zvec_field_schema_t *field = zvec_field_schema_create(name, ZVEC_DATA_TYPE_STRING, false, 0);
    bool ok = field && params &&
        (text ? zvec_index_params_set_fts_params(params, "jieba", NULL, NULL)
              : zvec_index_params_set_invert_params(params, true, false)) == ZVEC_OK &&
        zvec_field_schema_set_index_params(field, params) == ZVEC_OK &&
        zvec_collection_schema_add_field(schema, field) == ZVEC_OK;
    zvec_field_schema_destroy(field);
    zvec_index_params_destroy(params);
    return ok;
}

static bool add_embedding(zvec_collection_schema_t *schema) {
    zvec_index_params_t *flat = zvec_index_params_create(ZVEC_INDEX_TYPE_FLAT);
    zvec_field_schema_t *field = zvec_field_schema_create("embedding", ZVEC_DATA_TYPE_VECTOR_FP32, false, 4);
    bool ok = flat && field &&
        zvec_index_params_set_metric_type(flat, ZVEC_METRIC_TYPE_L2) == ZVEC_OK &&
        zvec_field_schema_set_index_params(field, flat) == ZVEC_OK &&
        zvec_collection_schema_add_field(schema, field) == ZVEC_OK;
    if (field) zvec_field_schema_destroy(field);
    if (flat) zvec_index_params_destroy(flat);
    return ok;
}

zvec_collection_t *ams_open(const char *path, bool create, bool vectors) {
    zvec_collection_t *collection = NULL;
    if (!create) {
        return zvec_collection_open(path, NULL, &collection) == ZVEC_OK ? collection : NULL;
    }
    zvec_collection_schema_t *schema = zvec_collection_schema_create("memory");
    bool ok = schema && add_field(schema, "scope_key", false) &&
        (vectors ? add_embedding(schema) : add_field(schema, "body", true)) &&
        zvec_collection_create_and_open(path, schema, NULL, &collection) == ZVEC_OK;
    zvec_collection_schema_destroy(schema);
    return ok ? collection : NULL;
}

bool ams_write(zvec_collection_t *collection, const char *pk, const char *scope, const char *body, const float *vector) {
    size_t success = 0, errors = 0;
    if (!body && !vector) {
        zvec_write_result_t *results = NULL;
        size_t count = 0;
        bool ok = zvec_collection_delete_with_results(collection, &pk, 1, &results, &count) == ZVEC_OK
            && count == 1 && (results[0].code == ZVEC_OK || results[0].code == ZVEC_ERROR_NOT_FOUND);
        if (results) zvec_write_results_free(results, count);
        return ok;
    }
    zvec_doc_t *doc = zvec_doc_create();
    const zvec_doc_t *input = doc;
    if (!doc) return false;
    zvec_doc_set_pk(doc, pk);
    bool ok =
        zvec_doc_add_field_by_value(doc, "scope_key", ZVEC_DATA_TYPE_STRING, scope, strlen(scope)) == ZVEC_OK &&
        (vector ? zvec_doc_add_field_by_value(doc, "embedding", ZVEC_DATA_TYPE_VECTOR_FP32, vector, 4 * sizeof(float))
                : zvec_doc_add_field_by_value(doc, "body", ZVEC_DATA_TYPE_STRING, body, strlen(body))) == ZVEC_OK &&
        zvec_collection_upsert(collection, &input, 1, &success, &errors) == ZVEC_OK && success == 1;
    zvec_doc_destroy(doc);
    return ok;
}

int ams_search(zvec_collection_t *collection, const char *filter, const char *text, const float *vector,
               int limit, int64_t *ids, float *scores) {
    zvec_vector_query_t *query = zvec_vector_query_create();
    zvec_fts_t *fts = vector ? NULL : zvec_fts_create();
    zvec_doc_t **docs = NULL;
    size_t count = 0;
    bool ok = query && zvec_vector_query_set_field_name(query, vector ? "embedding" : "body") == ZVEC_OK &&
        zvec_vector_query_set_topk(query, limit) == ZVEC_OK &&
        zvec_vector_query_set_filter(query, filter) == ZVEC_OK &&
        (vector ? zvec_vector_query_set_query_vector(query, vector, 4 * sizeof(float)) == ZVEC_OK
                : fts && zvec_fts_set_match_string(fts, text) == ZVEC_OK &&
                  zvec_vector_query_set_fts(query, fts) == ZVEC_OK) &&
        zvec_collection_query(collection, query, &docs, &count) == ZVEC_OK && count <= (size_t)limit;
    if (ok) {
        for (size_t i = 0; i < count; ++i) {
            ids[i] = strtoll(zvec_doc_get_pk_pointer(docs[i]), NULL, 10);
            scores[i] = zvec_doc_get_score(docs[i]);
        }
    }
    if (docs) zvec_docs_free(docs, count);
    if (fts) zvec_fts_destroy(fts);
    zvec_vector_query_destroy(query);
    return ok ? (int)count : -1;
}
