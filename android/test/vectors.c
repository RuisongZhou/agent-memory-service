#include <jni.h>
#include <zvec/c_api.h>

// Device-only integration test. Fail at the first failed C API call or assertion.
#define CHECK(expr) do { if (!(expr)) { failure = __LINE__; goto cleanup; } } while (0)
#define OK(expr) CHECK((expr) == ZVEC_OK)

JNIEXPORT jint JNICALL Java_com_kylinos_ai_memory_tests_BinderTest_vectors(
        JNIEnv *env, jclass clazz, jstring directory) {
    (void)clazz;
    const char *path = (*env)->GetStringUTFChars(env, directory, NULL);
    if (!path) return __LINE__;
    int failure = 0;
    const float vectors[][4] = {{1,0,0,0}, {0,1,0,0}, {0,0,1,0}};
    const char *ids[] = {"red", "green", "blue"};
    const float target[][4] = {{0,0.1f,0.9f,0}, {0.8f,0.2f,0,0}};
    const char *expected[] = {"blue", "red"};
    zvec_collection_t *collection = NULL;
    zvec_collection_schema_t *schema = zvec_collection_schema_create("synthetic");
    zvec_index_params_t *flat = zvec_index_params_create(ZVEC_INDEX_TYPE_FLAT);
    zvec_field_schema_t *field = zvec_field_schema_create("embedding", ZVEC_DATA_TYPE_VECTOR_FP32, false, 4);
    zvec_vector_query_t *query = NULL;
    zvec_doc_t *doc = NULL;
    zvec_doc_t **hits = NULL;
    size_t count = 0;
    CHECK(flat && field && schema);
    OK(zvec_index_params_set_metric_type(flat, ZVEC_METRIC_TYPE_L2));
    OK(zvec_field_schema_set_index_params(field, flat));
    OK(zvec_collection_schema_add_field(schema, field));
    OK(zvec_collection_create_and_open(path, schema, NULL, &collection));
    for (int i = 0; i < 3; i++) {
        doc = zvec_doc_create();
        CHECK(doc);
        zvec_doc_set_pk(doc, ids[i]);
        OK(zvec_doc_add_field_by_value(doc, "embedding", ZVEC_DATA_TYPE_VECTOR_FP32,
                                       vectors[i], sizeof vectors[i]));
        size_t written = 0, errors = 0;
        const zvec_doc_t *input = doc;
        OK(zvec_collection_insert(collection, &input, 1, &written, &errors));
        CHECK(written == 1 && errors == 0);
        zvec_doc_destroy(doc);
        doc = NULL;
    }
    OK(zvec_collection_flush(collection));
    OK(zvec_collection_close(collection));
    collection = NULL;
    OK(zvec_collection_open(path, NULL, &collection));
    for (int i = 0; i < 2; i++) {
        query = zvec_vector_query_create();
        CHECK(query);
        OK(zvec_vector_query_set_field_name(query, "embedding"));
        OK(zvec_vector_query_set_query_vector(query, target[i], sizeof target[i]));
        OK(zvec_vector_query_set_topk(query, 1));
        OK(zvec_collection_query(collection, query, &hits, &count));
        CHECK(count == 1 && !strcmp(zvec_doc_get_pk_pointer(hits[0]), expected[i]));
        zvec_docs_free(hits, count);
        hits = NULL;
        count = 0;
        zvec_vector_query_destroy(query);
        query = NULL;
    }
cleanup:
    if (hits) zvec_docs_free(hits, count);
    if (query) zvec_vector_query_destroy(query);
    if (doc) zvec_doc_destroy(doc);
    if (collection) zvec_collection_close(collection);
    if (field) zvec_field_schema_destroy(field);
    if (flat) zvec_index_params_destroy(flat);
    if (schema) zvec_collection_schema_destroy(schema);
    (*env)->ReleaseStringUTFChars(env, directory, path);
    return failure;
}
